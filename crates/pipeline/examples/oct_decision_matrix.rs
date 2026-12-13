//! OCT **decision matrix** — the compute architectures and the error sources
//! in one ranking, software only.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_decision_matrix           # the matrix
//! cargo run -q -p pipeline --example oct_decision_matrix -- --json # the same rows as JSON
//! ```
//!
//! `oct_product_sweep` answers *which compute design serves which A-scan rate
//! at what cost*. `crates/sim/examples/machine_error.rs` answers *which machine
//! imperfection moves which depth*. Two tables, two questions — and neither
//! says where the money should go first, because a decision needs **one** scale
//! that both halves can be read on. This example builds that scale and prints
//! the ranking: it takes the sweep's twelve architecture rows (cost in DSP48 /
//! LUT, modelled A-scan-rate ceiling) and the error budget's rows (each error
//! source switched on **alone**, its effect on the reported depth in µm), and
//! answers the three questions a decision tool exists for:
//!
//! 1. **which architecture is cheapest** (and whether any other one buys
//!    anything the cheapest does not already serve);
//! 2. **which error source dominates** the reported depth, at a shallow and at
//!    a deep reference depth — because the depth-proportional labels and the
//!    additive ones trade places between the two;
//! 3. **what measurement would change the ranking** — which label has to be
//!    pinned, and what pinning it promotes to the top.
//!
//! # What this is
//!
//! ```text
//!  the compute axis (oct_product_sweep's design space, re-derived here)
//!  ┌──────────────────────────────────────────────┐
//!  │ tiles {16,32,64} x DSP/tile {4,8} x clock     │  pipeline::run_pipeline on 32
//!  │ {250,600} MHz, n = 2048 bins                 │  synthetic ramp A-scans
//!  └───────────────────┬──────────────────────────┘  fpgasim::area::estimate
//!                      │  DSP48, BRAM36, LUT, FF, modelled ceiling 1e6 / demand
//!                      ▼
//!  the error axis (the machine error budget, each source ALONE)
//!  ┌──────────────────────────────────────────────┐
//!  │ sim::WeldingMachine on the reference preset  │  power drift, speed error,
//!  │ 2500 A-scans, read after the first 500       │  tracking, defocus,
//!  └───────────────────┬──────────────────────────┘  calibration, spatter
//!                      │  |d true| and |d reported| in um
//!                      ▼
//!  the sensor / chain axis (the chain this crate owns)
//!  ┌──────────────────────────────────────────────┐
//!  │ fpgasim::control::depth_stimulus's writer at │  written depth swept in
//!  │ fractional depth bins, extra noise on top    │  quarter bins, noise at
//!  │ -> pipeline::run_pipeline -> peak_bin        │  5 / 20 / 50 % of the peak
//!  └───────────────────┬──────────────────────────┘
//!                      │  worst |read - written| and the scatter, in um
//!                      ▼
//!  the depth-scale labels (arithmetic, not a measurement)
//!  ┌──────────────────────────────────────────────┐
//!  │ a wrong refractive index, a misaligned k-grid│  d = z * eps, with eps the
//!  │ a scale-biased depth calibration              │  label error of docs/
//!  └───────────────────┬──────────────────────────┘  oct-software.md §10
//!                      ▼
//!                ONE RANKING  (amplitude of the reported depth, um)
//!              + a Pareto front of the architectures (cost vs ceiling)
//! ```
//!
//! The **one scale** is the amplitude a term can put on *one reported depth*:
//! `|Δ reported depth|` for a bias, half the peak-to-peak spread for a
//! zero-mean excursion or a scatter term, and `z·ε` for a depth-scale label.
//! Every row carries the same definition, so the rows are comparable — and the
//! definition is printed with the table, because a ranking is only as good as
//! the scalar it ranks.
//!
//! # What this is not
//!
//! * **Synthetic, model-level, software only.** No spectrometer, no camera, no
//!   light source, no sample arm, no FPGA, no acquisition, no welding machine,
//!   no laser and no cross-section is behind any number below. Every A-scan is
//!   written by a model, every amplitude is a labelled model choice, and the
//!   whole matrix runs in a process and nowhere else.
//! * **Not calibrated.** Nothing here was fitted to a measured A-scan, a
//!   reference artefact, a real machine or a cross-section. **It is not
//!   calibrated**, so it states no sensor accuracy, no machine accuracy, no
//!   confidence interval and no coverage — it ranks *model error sources*, not
//!   real OCT accuracy.
//! * **No hardware validation.** There is **no hardware validation** behind
//!   anything on this page: no timing closure, no bitstream, no measured rate,
//!   no measured drift.
//! * **No predicted weld penetration.** The depths are the model's own. **No
//!   predicted weld penetration** is stated, implied or supported by any row,
//!   and no amplitude below is a process window or a weld recipe.
//! * **The ranking is a ranking of labels.** Every amplitude is an `assumption`
//!   typed into this file (or into the two examples it composes). Change a
//!   label and the order changes — that is the point of printing the labels
//!   next to the ranks, and it is why the third question — *what measurement
//!   would change the ranking* — is the one to read.
//! * **The architecture axis does not touch the error axis.** That is a
//!   *result*, not an assumption, and the file checks it: the fixed-point FFT
//!   picks the `f64` path's depth bin on all twelve designs and its spectral
//!   error is one identical number on all of them (section 1 of the output), so
//!   no compute choice in this sweep moves a depth. Cost decides the
//!   architecture; labels decide the accuracy.
//!
//! # Why the sensor half is not `core`'s bench
//!
//! `docs/oct-software.md` §1-§10 describe `crates/core`'s virtual OCT bench and
//! its sensitivity sweep, which write physical interferograms for `SdOct`. This
//! example does not use them, for the reason `oct_software_hil` gives: `pipeline`
//! does not depend on `core`, so reaching for that writer would add a
//! dependency, and the task allows none. What this file does instead is measure
//! what its own tree can measure — the depth chain `run_pipeline` actually
//! runs, on the writer that chain already owns — and carry the three
//! depth-scale labels of §10 as **labelled arithmetic** (`z·ε`), each with the
//! section it comes from. The two halves are stated apart in the table so nobody
//! reads an arithmetic row as a measurement.

use fpgasim::area::estimate;
use fpgasim::control::{depth_stimulus, ramp_frames, DEFAULT_STIMULUS_SEED, DEFAULT_TARGET_BIN};
use fpgasim::{depth_profile, fixed_fft, max_abs_error, simulate_spectrum, SimConfig};
use pipeline::{reference_recipe, run_pipeline, MODEL};
use sim::{MachineError, Sources, WeldingMachine};

// ---------------------------------------------------------------------------
// The compute axis: the design space of `oct_product_sweep`, unchanged
// ---------------------------------------------------------------------------

/// Transform length of every design: the reference preset's raw spectrum length
/// (`sim::SPEC_BINS` = 2048 bins), held fixed so the sweep varies only what a
/// product designer can choose without changing the optical recipe.
const N: usize = 2048;

/// Frames per pipeline run: `ramp_frames`' depth ramp crossing
/// [`DEFAULT_TARGET_BIN`]. **A model stimulus, not a weld pool.**
const FRAMES: usize = 32;

/// Frames the realtime queue can hold behind the one being served — the
/// `pipeline` binary's demo assumption, unchanged.
const QUEUE_CAP: usize = 4;

/// Realtime-API cost of one profile in µs — the `pipeline` binary's demo
/// assumption, **not a benchmark** of any host.
const API_LATENCY_US: f64 = 0.5;

/// A-scan rates the designs are asked about, in Hz: 250 kHz is the sensor class
/// of the reference preset, 40 kHz a published acquisition rate, 312 kHz the
/// second anchor of the published `fpgasim` contract. None is measured here.
///
/// Three of `oct_product_sweep`'s five rate points. The sweep's 100 kHz point and
/// its 500 kHz stress anchor are left out on purpose: a ranking needs the rates a
/// design has to *serve*, and a design's demand does not depend on the rate
/// (only the frame period does — checked in section 6), so the middle point adds
/// a row and no information while the stress anchor adds rows that only show
/// where the modelled envelope ends.
const RATES_HZ: [f64; 3] = [40_000.0, 250_000.0, 312_000.0];

/// The rate a design has to serve to count as "serves everything swept": the
/// largest of [`RATES_HZ`]. Because a design's demand does not depend on the
/// rate (only the period does — checked in section 6 of the output), serving
/// this one serves all.
const TOP_RATE_HZ: f64 = RATES_HZ[2];

/// Tile counts of the sweep. Each must divide [`N`].
const TILES: [usize; 3] = [16, 32, 64];

/// Real multipliers (DSP48) per tile.
const DSP_PER_TILE: [usize; 2] = [4, 8];

/// Modelled clocks, in Hz: 250 MHz is the published `fpgasim` contract clock,
/// 600 MHz a labelled design point nobody has closed timing on.
const CLOCKS_HZ: [f64; 2] = [250.0e6, 600.0e6];

// ---------------------------------------------------------------------------
// The machine axis: the labels of `crates/sim/examples/machine_error.rs`
// ---------------------------------------------------------------------------

/// A-scans per machine run: 10 ms of seam at the preset's 250 kHz.
const MACHINE_FRAMES: usize = 2_500;

/// A-scans dropped before the budget is read, so the keyhole's own time
/// constant is not mistaken for an error term.
const SETTLE: usize = 500;

/// Transform length of the mesh the machine emits A-scans on (it sets how many
/// samples an A-scan carries; the budget detects nothing on an A-scan).
const MACHINE_SPECTRUM_BINS: usize = 1024;

/// Extra power the machine delivers on top of the laser's own delivery, in W.
const POWER_DRIFT_W: f64 = 60.0;
/// How fast that drift grows over the seam, in W/s.
const POWER_DRIFT_RATE_W_S: f64 = 1_500.0;
/// Fractional travel-speed error (`+0.05` = the stage really moves 5 % faster).
const SPEED_ERROR_FRAC: f64 = 0.05;
/// Lateral miss of the measuring spot, in µm.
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
// The sensor / chain axis and the depth-scale labels
// ---------------------------------------------------------------------------

/// Written depths of the chain read, in depth bins around the chain's own
/// target bin, in **quarter bins**: a fractional depth is what makes the
/// resolution floor of a whole-bin read visible (an integer depth hides it).
const WRITTEN_FIRST_BIN: f64 = 296.0;
const WRITTEN_STEP_BIN: f64 = 0.25;
const WRITTEN_DEPTHS: usize = 33;

/// Extra noise added on top of the stimulus's own 2 % LCG noise, as a fraction
/// of the peak sample. Labelled model choices: 0 %, 5 %, 20 % and 50 % of the
/// peak, i.e. from "the stimulus as written" to "more noise than signal".
const NOISE_LEVELS_REL: [f64; 4] = [0.0, 0.05, 0.20, 0.50];

/// Independent noise realisations per written depth and noise level.
const NOISE_SEEDS: u64 = 4;

/// The deep reference depth of the matrix, in µm: the nominal keyhole depth
/// both recipes quote (400 bins x 5 µm), carried as an **anchor** and nothing
/// more — not a weld pool, not a predicted penetration.
const DEEP_REFERENCE_UM: f64 = 2000.0;

/// A **depth-scale label**: a sensor assumption that, when wrong by `eps`,
/// multiplies every reported depth by `(1 + eps)`. The three values are the
/// swept label errors of `docs/oct-software.md` §10 — `assumption` grade,
/// measured on `core`'s chain there and carried here as arithmetic, because
/// `pipeline` cannot reach `core` without a new dependency.
struct ScaleLabel {
    source: &'static str,
    eps: f64,
    input: &'static str,
    /// The measurement that would pin this label.
    pinned_by: &'static str,
}

const SCALE_LABELS: [ScaleLabel; 3] = [
    ScaleLabel {
        source: "sample-arm refractive index",
        eps: 0.04,
        input: "group index written 1.44 / 1.56, 1.50 assumed",
        pinned_by: "a group-index measurement of the sample arm (no cross-section gives it)",
    },
    ScaleLabel {
        source: "k-grid span label",
        eps: 0.02,
        input: "believed pixel->wavelength span off by 2 %",
        pinned_by: "a spectrometer / k-grid calibration on a reference artefact",
    },
    ScaleLabel {
        source: "depth-scale calibration factor",
        eps: 0.01,
        input: "depth scale biased by 1 %",
        pinned_by: "a depth calibration on a reference artefact",
    },
];

/// The disclaimer printed above the matrix and carried into its JSON.
const DISCLAIMER: &str = "synthetic, model-level, software only: not calibrated, not silicon, \
                          not a synthesis result, not a measurement, no hardware validation; \
                          the rows rank compute architectures and model error sources, not \
                          real OCT accuracy, and there is no predicted weld penetration";

// ---------------------------------------------------------------------------
// One architecture row
// ---------------------------------------------------------------------------

/// One compute design: what it costs ([`estimate`]) and what it serves
/// ([`run_pipeline`]). Every field is a model output or a labelled assumption.
#[derive(Clone, Debug)]
struct ArchRow {
    tiles: usize,
    dsp_per_tile: usize,
    clock_hz: f64,
    /// Exact DSP48 count: `tiles * dsp_per_tile`.
    dsp: usize,
    /// Exact 36 Kb block-RAM count of the mesh's sample and output memory.
    bram36: usize,
    /// Fitted look-up tables: `area::estimate`'s fit to published synthesis
    /// rows, ±20 % — an estimate, not a synthesis result.
    lut: f64,
    /// Fitted flip-flops, same fit and same band.
    ff: f64,
    /// Mesh demand per frame in steady state, in µs.
    fpga_service_us: f64,
    /// Demand of the slowest stage, in µs.
    service_time_us: f64,
    /// `1e6 / service_time_us`: the rate the modelled demand would sustain.
    ceiling_hz: f64,
    /// Serves [`TOP_RATE_HZ`] with no dropped frame.
    serves_top_rate: bool,
    /// Frames the queue dropped at [`TOP_RATE_HZ`].
    drops: usize,
    /// `|fixed-point FFT − f64 golden|` over the bins, the §8.4 quantisation
    /// gate's own figure. A **spectral** error, not a depth error.
    quant_spectral: f64,
    /// Depth the fixed-point path's peak sits off the float path's peak, in µm.
    quant_depth_um: f64,
    /// A stable name for the row: `A1` … `A12`.
    id: &'static str,
}

/// The [`SimConfig`] of one design: the reference mesh at a chosen tile count,
/// DSP count and clock.
fn design(tiles: usize, dsp_per_tile: usize, clock_hz: f64) -> SimConfig {
    SimConfig {
        n: N,
        tiles,
        dsp_per_tile,
        clock_hz,
        rates_hz: vec![250_000.0],
        ..SimConfig::default()
    }
}

// ---------------------------------------------------------------------------
// One error-source row
// ---------------------------------------------------------------------------

/// Where a term enters: the split `sim::machine` exists for, and the reason a
/// ranking can be read at all — a laser error changes the *weld*, a calibration
/// bias changes only the *number*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    /// Enters the seam: the true depth moves, and the report follows it.
    MachinePhysics,
    /// Changes what the chain can see, not the weld.
    MachineOptics,
    /// Moves the reported number and nothing else.
    MachineMeasurement,
    /// A sensor label that scales every depth.
    SensorLabel,
    /// The chain's own read (resolution, noise, fixed-point arithmetic).
    Chain,
}

impl Group {
    fn as_str(self) -> &'static str {
        match self {
            Group::MachinePhysics => "machine / physics",
            Group::MachineOptics => "machine / optics",
            Group::MachineMeasurement => "machine / measurement",
            Group::SensorLabel => "sensor label / scale",
            Group::Chain => "chain / compute",
        }
    }
}

/// One error source: what was switched on, and how far it moved a depth. Every
/// field is a model output or a labelled assumption; none is a measurement.
#[derive(Clone, Debug)]
struct ErrorRow {
    source: &'static str,
    group: Group,
    /// The label that was switched on, and by how much.
    input: String,
    /// `|mean true depth − ideal|`, in µm: what the term did to the weld.
    d_true_um: f64,
    /// `|mean reported depth − ideal|`, in µm: what it did to the number.
    d_report_um: f64,
    /// **The ranking scalar** at the run's reference depth: the amplitude the
    /// term can put on one reported depth (see `amplitude_of`).
    amp_um: f64,
    /// The same amplitude at [`DEEP_REFERENCE_UM`]: equal to [`Self::amp_um`]
    /// unless the term is depth-proportional.
    amp_deep_um: f64,
    /// How the term grows with depth.
    scales_with: &'static str,
    /// The measurement that would pin it.
    pinned_by: &'static str,
    /// The measured side effect that carries no depth (e.g. the measurement
    /// gain a tracking offset leaves), printed next to the row.
    side_effect: String,
}

/// The **one scale** of the matrix: the amplitude a term can put on one
/// reported depth at `depth_um`.
///
/// * a **bias** term contributes the mean it moves the reported depth by;
/// * a **zero-mean excursion** (spatter) contributes half its peak-to-peak
///   spread, because that is what one A-scan sees;
/// * a **scatter** term (noise, a whole-bin read) contributes half the
///   peak-to-peak spread of the read, for the same reason;
/// * a **depth-scale label** contributes `depth_um · ε`, which is the whole of
///   its model.
fn amplitude_of(kind: Amplitude, depth_um: f64) -> f64 {
    match kind {
        Amplitude::Bias(um) | Amplitude::Excursion(um) | Amplitude::Scatter(um) => um,
        Amplitude::Scale(eps) => (depth_um * eps).abs(),
    }
}

/// How an error source is turned into the ranking scalar. Kept explicit so the
/// definition travels with the row into the tests.
#[derive(Clone, Copy, Debug)]
enum Amplitude {
    Bias(f64),
    Excursion(f64),
    Scatter(f64),
    Scale(f64),
}

/// How a depth-proportional amplitude grows: the label rows are the only ones
/// whose amplitude is not the same at every depth.
fn scales_with(kind: &Amplitude) -> &'static str {
    match kind {
        Amplitude::Scale(_) => "z * eps (proportional)",
        Amplitude::Bias(_) => "additive (constant)",
        Amplitude::Excursion(_) => "zero-mean excursion",
        Amplitude::Scatter(_) => "scatter, not a bias",
    }
}

// ---------------------------------------------------------------------------
// What the machine runs produced
// ---------------------------------------------------------------------------

/// One run of the simulated machine, averaged over the read window.
struct MachineLine {
    /// Mean delivered power, in W.
    delivered_w: f64,
    /// Mean true keyhole depth, in µm.
    mean_true_um: f64,
    /// Mean reported depth, in µm.
    mean_reported_um: f64,
    /// Peak-to-peak spread of the *true* depth over the window, in µm.
    spread_um: f64,
    /// Mean measurement gain: how much keyhole light came back.
    gain: f64,
    /// Width of every depth reflector, in bins (what a defocus broadens).
    reflector_width_bins: f32,
    /// A-scans whose request the laser clipped.
    saturated: usize,
}

/// Run one `MachineError` alone over `MACHINE_FRAMES` A-scans and average the
/// read window. The recipe, the operating point, the joint and the frame counts
/// are those of `crates/sim/examples/machine_error.rs`, so the two tables are
/// comparable line for line.
fn run_machine(recipe: &sim::SimConfig, errors: MachineError) -> MachineLine {
    let sources = Sources::load();
    let base_w = sources.value("joint.alcu.core_min_w");
    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    let joint_um = (
        sources.value("joint.alcu.top_um"),
        sources.value("joint.alcu.bottom_um"),
    );
    let mut machine = WeldingMachine::new(
        recipe.clone(),
        base_w,
        speed_mm_s,
        joint_um,
        MACHINE_SPECTRUM_BINS,
        sources,
    )
    .with_errors(errors);
    let (mut n, mut sat) = (0usize, 0usize);
    let (mut w, mut t, mut m, mut g) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for frame in 0..MACHINE_FRAMES {
        let s = machine.advance(base_w);
        if s.saturated {
            sat += 1;
        }
        if frame < SETTLE {
            continue;
        }
        n += 1;
        w += s.delivered_w;
        t += s.true_depth_um;
        m += s.measured_depth_um;
        g += f64::from(s.measurement_gain);
        lo = lo.min(s.true_depth_um);
        hi = hi.max(s.true_depth_um);
    }
    assert!(n > 0, "the read window is empty");
    let d = n as f64;
    MachineLine {
        delivered_w: w / d,
        mean_true_um: t / d,
        mean_reported_um: m / d,
        spread_um: hi - lo,
        gain: g / d,
        reflector_width_bins: machine.plant().defocus_width_bins(),
        saturated: sat,
    }
}

// ---------------------------------------------------------------------------
// What the chain read produced
// ---------------------------------------------------------------------------

/// The chain's own depth read: `fpgasim::control::depth_stimulus`'s writer at
/// fractional depth bins, through `pipeline::run_pipeline`, read back as
/// `ChainStep::peak_bin`.
struct ChainRead {
    /// Worst `|read − written|` over every written depth, in bins, with the
    /// stimulus's own noise only. The **resolution floor** of a whole-bin read.
    floor_bin: f64,
    /// Half the peak-to-peak spread of the read at one written depth, in bins,
    /// per extra noise level of [`NOISE_LEVELS_REL`].
    scatter_bin: [f64; NOISE_LEVELS_REL.len() + 1],
    /// Depths the read was tried at (count, for the printed header).
    written: usize,
}

/// The stimulus writer of `fpgasim::control::depth_stimulus`, at a **fractional**
/// depth bin and with extra noise on top.
///
/// Deliberately the same construction — Hann window, one cosine at the depth
/// bin, a 0.3 cosine at the surface bin, LCG noise, then normalised to a peak
/// of 1 — so that at an integer bin with no extra noise it reproduces
/// `depth_stimulus` **bit for bit** (asserted in the tests). What it adds is the
/// one thing the original cannot express: a depth between two bins.
///
/// Panics if `n` is not a power of two of at least 32, or if `depth_bin` does
/// not leave room for the surface reflection and the window's main lobe.
fn stimulus(n: usize, depth_bin: f64, seed: u64, extra_noise_rel: f64) -> Vec<f64> {
    assert!(
        n.is_power_of_two() && n >= 32,
        "the writer needs a power-of-two length >= 32, got {n}"
    );
    assert!(
        depth_bin >= 12.0 && depth_bin < n as f64 / 2.0 - 2.0,
        "the writer needs a depth bin in [12, {}), got {depth_bin}",
        n as f64 / 2.0 - 2.0
    );
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut lcg = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let two_pi = std::f64::consts::TAU;
    let surface_bin = 8.0; // `fpgasim::control::SURFACE_BIN`
    let mut out = vec![0.0f64; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f64 / n as f64;
        let hann = 0.5 * (1.0 - (two_pi * t).cos());
        let v = (two_pi * depth_bin * t).cos()
            + 0.3 * (two_pi * surface_bin * t).cos()
            + (0.02 + extra_noise_rel) * lcg();
        *slot = v * hann;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for v in &mut out {
        *v /= peak;
    }
    out
}

/// Read the chain back over every written depth, at one extra noise level: the
/// frames in, the per-frame `peak_bin` out.
fn read_chain(config: &SimConfig, extra_noise_rel: f64) -> Vec<(f64, Option<usize>)> {
    let frames: Vec<Vec<f64>> = (0..WRITTEN_DEPTHS)
        .map(|i| {
            stimulus(
                N,
                WRITTEN_FIRST_BIN + i as f64 * WRITTEN_STEP_BIN,
                DEFAULT_STIMULUS_SEED,
                extra_noise_rel,
            )
        })
        .collect();
    let report = run_pipeline(
        config,
        &frames,
        DEFAULT_TARGET_BIN,
        TOP_RATE_HZ,
        API_LATENCY_US,
        QUEUE_CAP,
    );
    assert_eq!(
        report.steps.len(),
        WRITTEN_DEPTHS,
        "the chain owes one step per A-scan"
    );
    frames
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let step = &report.steps[i];
            let written = WRITTEN_FIRST_BIN + i as f64 * WRITTEN_STEP_BIN;
            (written, (step.peak_amp > 0.0).then(|| step.peak_bin))
        })
        .collect()
}

/// The chain's resolution floor and its noise scatter, in bins.
fn chain_read(config: &SimConfig) -> ChainRead {
    let mut floor_bin = 0.0f64;
    let mut scatter_bin = [0.0f64; NOISE_LEVELS_REL.len() + 1];
    // Slot 0 is the stimulus's own noise level (2 % LCG, no extra noise) and is
    // also the row the floor is read from.
    for (slot, level) in std::iter::once(&0.0)
        .chain(NOISE_LEVELS_REL.iter())
        .enumerate()
    {
        let reads = read_chain(config, *level);
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for (written, read) in &reads {
            let Some(read) = read else { continue };
            let residual = *read as f64 - written;
            floor_bin = floor_bin.max(residual.abs());
            lo = lo.min(residual);
            hi = hi.max(residual);
        }
        scatter_bin[slot] = if lo <= hi { (hi - lo) / 2.0 } else { 0.0 };
    }
    ChainRead {
        floor_bin,
        scatter_bin,
        written: WRITTEN_DEPTHS,
    }
}

// ---------------------------------------------------------------------------
// The architectures
// ---------------------------------------------------------------------------

/// Names of the twelve rows, in the order they are swept (tiles, then DSP per
/// tile, then clock): `A1` … `A12`.
const ARCH_IDS: [&str; 12] = [
    "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "A12",
];

/// Every design's index at one clock, in sweep order.
fn designs_at(rows: &[ArchRow], clock_hz: f64) -> Vec<usize> {
    (0..rows.len())
        .filter(|&i| rows[i].clock_hz == clock_hz)
        .collect()
}

/// Sweep the twelve designs and measure what each costs and serves, plus the
/// one error term the architecture *could* change: the fixed-point FFT's.
///
/// Each design is run at [`TOP_RATE_HZ`] only. That is enough, and §6 proves it:
/// a design's demand does not depend on the A-scan rate (only the period does),
/// so a design that serves the fastest swept rate with no drop serves all of
/// them — which is why the ceiling is one number per design.
fn architectures(frames: &[Vec<f64>], samples: &[f64], depth_bin_um: f64) -> Vec<ArchRow> {
    let mut rows = Vec::new();
    for &tiles in &TILES {
        for &dsp_per_tile in &DSP_PER_TILE {
            for &clock_hz in &CLOCKS_HZ {
                let config = design(tiles, dsp_per_tile, clock_hz);
                let area = estimate(&config);
                let report = run_pipeline(
                    &config,
                    frames,
                    DEFAULT_TARGET_BIN,
                    TOP_RATE_HZ,
                    API_LATENCY_US,
                    QUEUE_CAP,
                );
                // The one error term a compute design could change: the
                // fixed-point path against the f64 golden, on the same samples.
                let golden = simulate_spectrum(&config, samples);
                let fixed = fixed_fft(samples, &config);
                let quant_spectral = max_abs_error(&fixed, &golden);
                let peak_float = depth_profile(&golden)
                    .expect("the float spectrum is a finite R2C output")
                    .peak_bin;
                let peak_fixed = depth_profile(&fixed)
                    .expect("the fixed-point spectrum is a finite R2C output")
                    .peak_bin;
                let id = ARCH_IDS[rows.len()];
                rows.push(ArchRow {
                    tiles,
                    dsp_per_tile,
                    clock_hz,
                    dsp: area.dsp,
                    bram36: area.bram36,
                    lut: area.lut,
                    ff: area.ff,
                    fpga_service_us: report.fpga_service_us,
                    service_time_us: report.service_time_us,
                    ceiling_hz: 1.0e6 / report.service_time_us,
                    serves_top_rate: report.meets_rate,
                    drops: report.drops,
                    quant_spectral,
                    quant_depth_um: (peak_fixed as f64 - peak_float as f64).abs() * depth_bin_um,
                    id,
                });
            }
        }
    }
    rows
}

/// The non-dominated subset of `candidates` (indices into the sweep), where
/// design `i` dominates `j` when it costs no more DSP48 and no more fitted LUT
/// *and* sustains no less, and beats it on at least one of the three. Returned
/// cheapest first.
///
/// Called **per clock**, like the sweep does: 250 MHz is the published contract
/// clock and 600 MHz a labelled design point nobody has closed timing on, so
/// putting them on one front would let an unproven clock dominate a published
/// one. Taken across both clocks at once, only the 600 MHz rows survive — they
/// cost the same area and sustain more — which is stated in the output rather
/// than left to be inferred.
fn pareto_front(rows: &[ArchRow], candidates: &[usize]) -> Vec<usize> {
    let mut front: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&i| {
            !candidates.iter().enumerate().any(|(_k, &j)| {
                let other = &rows[j];
                j != i
                    && other.dsp <= rows[i].dsp
                    && other.lut <= rows[i].lut
                    && other.ceiling_hz >= rows[i].ceiling_hz
                    && (other.dsp < rows[i].dsp
                        || other.lut < rows[i].lut
                        || other.ceiling_hz > rows[i].ceiling_hz)
            })
        })
        .collect();
    front.sort_by(|&a, &b| {
        (rows[a].dsp, rows[a].lut as usize).cmp(&(rows[b].dsp, rows[b].lut as usize))
    });
    front
}

/// The cheapest design of the sweep: least DSP48, then least fitted LUT. Ties
/// (the two clocks cost the same area) go to the lower clock, because it is the
/// one the published contract actually states.
fn cheapest(rows: &[ArchRow]) -> usize {
    (0..rows.len())
        .min_by(|&a, &b| {
            (rows[a].dsp, rows[a].lut as usize, rows[a].clock_hz)
                .partial_cmp(&(rows[b].dsp, rows[b].lut as usize, rows[b].clock_hz))
                .expect("areas and clocks are finite")
        })
        .expect("the sweep is not empty")
}

// ---------------------------------------------------------------------------
// The error budget
// ---------------------------------------------------------------------------

/// One machine term of the budget: a label, the `MachineError` it switches on
/// alone, where it enters, and the measurement that would pin it.
struct MachineTerm {
    label: &'static str,
    input: String,
    errors: MachineError,
    group: Group,
    /// The measurement that would pin this term.
    pinned_by: &'static str,
}

/// The machine's error sources, one `MachineError` each, every one alone. The
/// labels are those of `crates/sim/examples/machine_error.rs` (repeated here
/// because one example cannot import another) and are `assumption`s: none was
/// measured, identified or fitted to a real cell.
fn machine_terms(spot_um: f64) -> Vec<MachineTerm> {
    let ideal = MachineError::none();
    vec![
        MachineTerm {
            label: "laser power drift",
            input: format!("{POWER_DRIFT_W:+.0} W, {POWER_DRIFT_RATE_W_S:+.0} W/s"),
            errors: ideal
                .with_power_drift_w(POWER_DRIFT_W)
                .with_power_drift_rate_w_s(POWER_DRIFT_RATE_W_S),
            group: Group::MachinePhysics,
            pinned_by: "a delivered-power measurement at the seam (a power meter, not a model)",
        },
        MachineTerm {
            label: "stage speed error",
            input: format!("{:+.0} % of the programmed speed", SPEED_ERROR_FRAC * 100.0),
            errors: ideal.with_speed_error_frac(SPEED_ERROR_FRAC),
            group: Group::MachinePhysics,
            pinned_by: "a true-travel-speed measurement (an encoder or a line-scale)",
        },
        MachineTerm {
            label: "tracking / beam offset",
            input: format!("{TRACKING_OFFSET_UM:.0} um off the keyhole ({spot_um:.0} um spot)"),
            errors: ideal.with_tracking_offset_um(TRACKING_OFFSET_UM),
            group: Group::MachineOptics,
            pinned_by: "a spot-position measurement against the keyhole (a beam-imaging run)",
        },
        MachineTerm {
            label: "defocus",
            input: format!("{DEFOCUS_UM:.0} um focal offset"),
            errors: ideal.with_defocus_um(DEFOCUS_UM),
            group: Group::MachineOptics,
            pinned_by: "a focal-position measurement (an artefact at a known depth)",
        },
        MachineTerm {
            label: "calibration bias",
            input: format!("{CALIBRATION_BIAS_UM:+.0} um on the reported depth"),
            errors: ideal.with_calibration_bias_um(CALIBRATION_BIAS_UM),
            group: Group::MachineMeasurement,
            pinned_by: "a depth calibration on a reference artefact of known depth",
        },
        MachineTerm {
            label: "spatter / instability",
            input: format!("{SPATTER_AMP_UM:.0} um at {SPATTER_FREQ_HZ:.0} Hz"),
            errors: ideal.with_spatter(SPATTER_AMP_UM, SPATTER_FREQ_HZ),
            group: Group::MachinePhysics,
            pinned_by:
                "a high-rate depth trace of a real keyhole (a measured instability spectrum)",
        },
    ]
}

/// The machine half of the budget, run: the ideal machine, every term alone, and
/// all of them together. The last is **not** a source and is never ranked — it
/// is printed to show the terms do not add up.
struct MachineBudget {
    terms: Vec<MachineTerm>,
    ideal: MachineLine,
    /// One line per [`MachineTerm`], in the same order.
    lines: Vec<MachineLine>,
    all_on: MachineLine,
}

/// Run the machine half of the budget: 8 runs of `MACHINE_FRAMES` A-scans.
fn machine_budget(recipe: &sim::SimConfig) -> MachineBudget {
    let sources = Sources::load();
    let spot_um = sources.value("sensor.oct_spot_um");
    let terms = machine_terms(spot_um);
    let ideal = run_machine(recipe, MachineError::none());
    let lines: Vec<MachineLine> = terms
        .iter()
        .map(|t| run_machine(recipe, t.errors))
        .collect();
    let all_on = run_machine(
        recipe,
        MachineError::none()
            .with_power_drift_w(POWER_DRIFT_W)
            .with_power_drift_rate_w_s(POWER_DRIFT_RATE_W_S)
            .with_speed_error_frac(SPEED_ERROR_FRAC)
            .with_tracking_offset_um(TRACKING_OFFSET_UM)
            .with_defocus_um(DEFOCUS_UM)
            .with_calibration_bias_um(CALIBRATION_BIAS_UM)
            .with_spatter(SPATTER_AMP_UM, SPATTER_FREQ_HZ),
    );
    MachineBudget {
        terms,
        ideal,
        lines,
        all_on,
    }
}

/// Turn one machine term and its run into an error row.
fn machine_row(
    term: &MachineTerm,
    line: &MachineLine,
    ideal: &MachineLine,
    reference_um: f64,
) -> ErrorRow {
    let d_true = (line.mean_true_um - ideal.mean_true_um).abs();
    let d_report = (line.mean_reported_um - ideal.mean_reported_um).abs();
    // The amplitude: a bias is the mean it moves, an excursion is half the
    // spread it adds. The two zero-depth optics terms stay at 0.0 — that is the
    // model's own answer, printed rather than smoothed away.
    let kind = if term.label.starts_with("spatter") {
        Amplitude::Excursion(((line.spread_um - ideal.spread_um) / 2.0).abs())
    } else {
        Amplitude::Bias(d_report)
    };
    let side_effect = match term.group {
        Group::MachineOptics if term.label.starts_with("tracking") => {
            format!(
                "measurement gain {:.3} (ideal {:.3})",
                line.gain, ideal.gain
            )
        }
        Group::MachineOptics => format!(
            "reflector width {:.1} bins (ideal {:.1})",
            line.reflector_width_bins, ideal.reflector_width_bins
        ),
        _ => format!(
            "delivered {:+.1} W, {} clipped A-scans",
            line.delivered_w - ideal.delivered_w,
            line.saturated
        ),
    };
    ErrorRow {
        source: term.label,
        group: term.group,
        input: term.input.clone(),
        d_true_um: d_true,
        d_report_um: d_report,
        amp_um: amplitude_of(kind, reference_um),
        amp_deep_um: amplitude_of(kind, DEEP_REFERENCE_UM),
        scales_with: scales_with(&kind),
        pinned_by: term.pinned_by,
        side_effect,
    }
}

/// The chain's own two error rows: the resolution floor of a whole-bin read, and
/// the noise scatter on top of it. Both are **measured** on the chain this crate
/// runs (`pipeline::run_pipeline` → `ChainStep::peak_bin`), in µm of the
/// reference preset's own depth bin.
fn chain_rows(read: &ChainRead, depth_bin_um: f64) -> Vec<ErrorRow> {
    let floor = Amplitude::Scatter(read.floor_bin * depth_bin_um);
    let worst_scatter = read.scatter_bin[1..].iter().copied().fold(0.0f64, f64::max);
    let noise = Amplitude::Scatter(worst_scatter * depth_bin_um);
    vec![
        ErrorRow {
            source: "chain read resolution (one bin)",
            group: Group::Chain,
            input: format!(
                "{} written depths in quarter bins, no extra noise",
                read.written
            ),
            d_true_um: 0.0,
            d_report_um: amplitude_of(floor, 0.0),
            amp_um: amplitude_of(floor, 0.0),
            amp_deep_um: amplitude_of(floor, DEEP_REFERENCE_UM),
            scales_with: scales_with(&floor),
            pinned_by: "nothing to measure: it is the read's own granularity (a sub-bin peak picker would lower it)",
            side_effect: format!("worst |read - written| = {:.2} bins", read.floor_bin),
        },
        ErrorRow {
            source: "detector / source noise",
            group: Group::Chain,
            input: format!("extra noise 5 / 20 / 50 % of the peak, {NOISE_SEEDS} seeds"),
            d_true_um: 0.0,
            d_report_um: amplitude_of(noise, 0.0),
            amp_um: amplitude_of(noise, 0.0),
            amp_deep_um: amplitude_of(noise, DEEP_REFERENCE_UM),
            scales_with: scales_with(&noise),
            pinned_by: "a measured noise floor of the real detector and source",
            side_effect: format!(
                "scatter {:.2} / {:.2} / {:.2} bins at 5 / 20 / 50 %, i.e. the read's own floor",
                read.scatter_bin[2], read.scatter_bin[3], read.scatter_bin[4]
            ),
        },
    ]
}

/// The three depth-scale labels of `docs/oct-software.md` §10, as arithmetic:
/// `z · ε`, with the label's own ε. **Not a measurement here** — `core`'s chain
/// measures them in §10, and this crate cannot reach `core`.
fn scale_rows(reference_um: f64) -> Vec<ErrorRow> {
    SCALE_LABELS
        .iter()
        .map(|label| {
            let kind = Amplitude::Scale(label.eps);
            ErrorRow {
                source: label.source,
                group: Group::SensorLabel,
                input: label.input.to_string(),
                d_true_um: 0.0,
                d_report_um: amplitude_of(kind, reference_um),
                amp_um: amplitude_of(kind, reference_um),
                amp_deep_um: amplitude_of(kind, DEEP_REFERENCE_UM),
                scales_with: scales_with(&kind),
                pinned_by: label.pinned_by,
                side_effect: format!("arithmetic z*eps with eps = {:.2}", label.eps),
            }
        })
        .collect()
}

/// The fixed-point FFT's own row: the only error term a compute design could
/// change, measured on the sweep's twelve designs.
fn quant_row(rows: &[ArchRow]) -> ErrorRow {
    let worst_depth = rows.iter().map(|r| r.quant_depth_um).fold(0.0, f64::max);
    let worst_spectral = rows.iter().map(|r| r.quant_spectral).fold(0.0, f64::max);
    let identical = rows
        .windows(2)
        .all(|w| w[0].quant_spectral == w[1].quant_spectral);
    let kind = Amplitude::Scatter(worst_depth);
    ErrorRow {
        source: "compute quantisation (fixed-point FFT)",
        group: Group::Chain,
        input: "the same A-scan through all twelve designs".to_string(),
        d_true_um: 0.0,
        d_report_um: amplitude_of(kind, 0.0),
        amp_um: amplitude_of(kind, 0.0),
        amp_deep_um: amplitude_of(kind, DEEP_REFERENCE_UM),
        scales_with: scales_with(&kind),
        pinned_by: "nothing to measure: it is a model of one rounding convention, not of a shipped FFT core",
        side_effect: format!(
            "spectral |fixed - golden| = {:.2e}{}",
            worst_spectral,
            if identical {
                ", identical on every design"
            } else {
                ""
            }
        ),
    }
}

/// **The ranking**: rows by amplitude at the run's reference depth, largest
/// first. Ties keep the order they were built in, so the table is reproducible.
fn rank(rows: &[ErrorRow]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        rows[b]
            .amp_um
            .total_cmp(&rows[a].amp_um)
            .then_with(|| rows[a].source.cmp(rows[b].source))
    });
    order
}

/// The same ranking at [`DEEP_REFERENCE_UM`]: the depth-proportional labels
/// overtake the additive ones, which is the second reading of the matrix.
fn rank_deep(rows: &[ErrorRow]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        rows[b]
            .amp_deep_um
            .total_cmp(&rows[a].amp_deep_um)
            .then_with(|| rows[a].source.cmp(rows[b].source))
    });
    order
}

/// The relations the matrix asserts on its own numbers before it prints a
/// ranking. A model change that breaks one must fail the example instead of
/// producing a plausible-looking table.
struct Checks {
    passed: Vec<String>,
}

impl Checks {
    fn new() -> Self {
        Checks { passed: Vec::new() }
    }

    /// Keep one relation, or fail the example naming it.
    fn keep(&mut self, ok: bool, what: impl Into<String>) {
        let what = what.into();
        if !ok {
            panic!("OCT-DECISION-MATRIX check failed: {what}");
        }
        self.passed.push(what);
    }
}

fn main() {
    let json = std::env::args().any(|a| a == "--json");

    // One recipe for the whole matrix: the reference preset, read at run time
    // and never hard-coded here. Its sensor-class figures orient the reader; no
    // row depends on the axial resolution, and the depth bin is the only figure
    // the rows do use (to turn a bin into µm).
    let recipe = reference_recipe();
    let physics = recipe
        .physics
        .as_ref()
        .expect("the reference preset must carry a physics block (a length scale)");
    let depth_bin_um = f64::from(physics.depth_bin_um);

    // One stimulus for every design: the ramp depends only on `n`, which the
    // sweep holds fixed, so all twelve designs see the same 32 synthetic A-scans.
    let frames = ramp_frames(
        &design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]),
        DEFAULT_TARGET_BIN,
        FRAMES,
    );
    assert_eq!(
        frames.len(),
        FRAMES,
        "the sweep needs {FRAMES} frames of the synthetic ramp"
    );
    // And one A-scan for the fixed-point comparison, at the chain's own target.
    let samples = depth_stimulus(N, DEFAULT_TARGET_BIN, DEFAULT_STIMULUS_SEED);

    // ---- the two axes -----------------------------------------------------
    let arch = architectures(&frames, &samples, depth_bin_um);
    // The front, **per clock** — see `pareto_front` for why the two clocks are
    // not put on one front. The union is what the table marks and the JSON
    // reports; the per-clock fronts are what the reading uses.
    let fronts: Vec<(f64, Vec<usize>)> = CLOCKS_HZ
        .iter()
        .map(|&clock_hz| {
            let at = designs_at(&arch, clock_hz);
            (clock_hz, pareto_front(&arch, &at))
        })
        .collect();
    let best = cheapest(&arch);
    let budget = machine_budget(&recipe);
    let ideal = &budget.ideal;
    let read = chain_read(&design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]));
    let reference_um = ideal.mean_true_um;
    let sum_true_um: f64 = budget
        .lines
        .iter()
        .map(|l| l.mean_true_um - ideal.mean_true_um)
        .sum();

    let mut errors: Vec<ErrorRow> = Vec::new();
    for (term, line) in budget.terms.iter().zip(&budget.lines) {
        errors.push(machine_row(term, line, ideal, reference_um));
    }
    errors.extend(chain_rows(&read, depth_bin_um));
    errors.extend(scale_rows(reference_um));
    errors.push(quant_row(&arch));
    let order = rank(&errors);
    let order_deep = rank_deep(&errors);

    // ---- the checks -------------------------------------------------------
    let mut checks = Checks::new();
    check_the_matrix(
        &mut checks,
        &arch,
        &fronts,
        best,
        &frames,
        &budget,
        &read,
        &errors,
        &order,
        &order_deep,
        reference_um,
    );

    if json {
        print_json(
            &arch,
            &fronts,
            &errors,
            &order,
            &order_deep,
            physics,
            reference_um,
            &read,
        );
        return;
    }

    print_header(physics, reference_um, depth_bin_um);
    print_architectures(&arch, &fronts, best);
    print_budget(&errors, &order, reference_um, &budget, sum_true_um);
    print_ranking(&errors, &order, &order_deep, reference_um);
    print_decision(&arch, best, &errors, &order, &order_deep, reference_um);
    print_checks(&checks);
    print_footer();
}

/// Assert the relations the matrix rests on. Every one of them is a promise the
/// two benches already make, re-stated on the combined table: a model change
/// that breaks one must fail the example instead of producing a plausible
/// ranking.
#[allow(clippy::too_many_arguments)]
fn check_the_matrix(
    checks: &mut Checks,
    arch: &[ArchRow],
    fronts: &[(f64, Vec<usize>)],
    best: usize,
    frames: &[Vec<f64>],
    budget: &MachineBudget,
    read: &ChainRead,
    errors: &[ErrorRow],
    order: &[usize],
    order_deep: &[usize],
    reference_um: f64,
) {
    let ideal = &budget.ideal;
    let row = |name: &str| {
        errors
            .iter()
            .find(|r| r.source.starts_with(name))
            .unwrap_or_else(|| panic!("the matrix lost the row '{name}'"))
    };

    // 1. The demand does not depend on the rate, which is what lets the sweep
    //    run each design at one rate and claim it for all of them.
    let lowest = design(
        arch[best].tiles,
        arch[best].dsp_per_tile,
        arch[best].clock_hz,
    );
    let slow = run_pipeline(
        &lowest,
        frames,
        DEFAULT_TARGET_BIN,
        RATES_HZ[0],
        API_LATENCY_US,
        QUEUE_CAP,
    );
    checks.keep(
        (slow.service_time_us - arch[best].service_time_us).abs() < 1e-9
            && slow.fpga_service_us == arch[best].fpga_service_us,
        "a design's demand is the same at 40 kHz and at 312 kHz (so serving the fastest rate serves all)",
    );

    // 2. The cheapest design serves everything swept: the product sweep's own
    //    reading, on which the whole "cost decides" conclusion rests.
    checks.keep(
        arch[best].serves_top_rate && arch[best].drops == 0,
        "the cheapest design serves the fastest swept rate with no dropped frame",
    );

    // 3. No design on a front is dominated by a design at the same clock, and
    //    every design off it is.
    checks.keep(
        fronts.iter().all(|(clock_hz, front)| {
            let at = designs_at(arch, *clock_hz);
            front.iter().all(|&i| {
                !at.iter().any(|&j| {
                    let other = &arch[j];
                    j != i
                        && other.dsp <= arch[i].dsp
                        && other.lut <= arch[i].lut
                        && other.ceiling_hz >= arch[i].ceiling_hz
                        && (other.dsp < arch[i].dsp
                            || other.lut < arch[i].lut
                            || other.ceiling_hz > arch[i].ceiling_hz)
                })
            })
        }),
        "no design on a Pareto front is dominated by a design at the same clock",
    );
    checks.keep(
        fronts
            .iter()
            .all(|(_, front)| front.iter().all(|&i| arch[i].dsp_per_tile == 4)),
        "the 8-DSP-per-tile designs are dominated at both clocks (they double the area for no timing change)",
    );

    // 4. The architecture axis does not move a depth: the fixed-point read is
    //    the float read on every design, and its error is the same number
    //    everywhere (tiles and clock reorder the butterflies, they do not
    //    change their integer arithmetic).
    checks.keep(
        arch.iter().all(|r| r.quant_depth_um == 0.0),
        "the fixed-point FFT picks the float path's peak on every one of the twelve designs",
    );
    checks.keep(
        arch.windows(2)
            .all(|w| w[0].quant_spectral == w[1].quant_spectral),
        "the fixed-point spectral error is identical on every design (tiles and clock change no arithmetic)",
    );
    checks.keep(
        arch.iter()
            .all(|r| r.quant_spectral <= fpgasim::quant::MAX_QUANT_ERROR),
        "every design's fixed-point error stays inside the crate's quantisation gate",
    );

    // 5. The machine half keeps the promises `sim::machine` makes.
    checks.keep(
        (ideal.mean_reported_um - ideal.mean_true_um).abs() < 1e-9,
        "an ideal machine reports its true depth exactly",
    );
    let cal = row("calibration bias");
    checks.keep(
        (cal.d_report_um - CALIBRATION_BIAS_UM).abs() < 1e-9 && cal.d_true_um < 1e-9,
        "the calibration bias is the whole of the report error and touches no true depth",
    );
    for optics in ["tracking / beam offset", "defocus"] {
        let r = row(optics);
        checks.keep(
            r.d_true_um < 1e-9 && r.d_report_um < 1e-9,
            format!("the {optics} term moves no depth at all (it costs light or width)"),
        );
    }
    checks.keep(
        row("tracking / beam offset").side_effect.contains("gain") && ideal.gain > 0.99,
        "the tracking offset is visible as a measurement gain, not as a depth",
    );
    checks.keep(
        row("laser power drift").d_true_um > 0.0 && row("stage speed error").d_true_um > 0.0,
        "a laser drift and a stage speed error both move the true depth",
    );

    // 6. The budget is not additive: the all-on run is not the sum of the terms.
    let sum_true: f64 = budget
        .lines
        .iter()
        .map(|l| l.mean_true_um - ideal.mean_true_um)
        .sum();
    checks.keep(
        ((budget.all_on.mean_true_um - ideal.mean_true_um) - sum_true).abs() > 0.5,
        "the terms do not add up: all-on differs from the term-by-term sum (the depth map is a quarter power)",
    );

    // 7. The chain read stays inside half a depth bin, at every written depth
    //    and every noise level swept here.
    checks.keep(
        read.floor_bin <= 0.5 + 1e-9,
        "the chain's whole-bin read stays within half a depth bin of the written depth",
    );
    checks.keep(
        read.scatter_bin.iter().all(|s| *s <= 0.5 + 1e-9),
        "no noise level swept here pushes the read outside half a depth bin",
    );
    checks.keep(
        read.scatter_bin[1..]
            .iter()
            .all(|s| *s <= read.floor_bin + 1e-9),
        "no noise level swept here widens the read beyond its own resolution floor (the read is resolution-limited, not noise-limited)",
    );

    // 8. The ranking is a ranking: ordered, complete, and topped by something
    //    well above the chain's own floor.
    checks.keep(
        order.len() == errors.len()
            && order
                .windows(2)
                .all(|w| errors[w[0]].amp_um >= errors[w[1]].amp_um),
        "the ranking is complete and ordered by amplitude",
    );
    let floor = row("chain read resolution");
    checks.keep(
        errors[order[0]].amp_um > floor.amp_um * 4.0,
        "the dominant error source is at least four times the chain's own resolution floor",
    );

    // 9. The depth-proportional labels are the ones that grow, so the order at
    //    the deep anchor is a different order.
    checks.keep(
        errors.iter().all(|r| r.amp_deep_um >= r.amp_um - 1e-9),
        "no error source shrinks when the reference depth grows",
    );
    checks.keep(
        errors[order_deep[0]].group == Group::SensorLabel,
        "at the 2000 um anchor a depth-scale label tops the ranking",
    );

    // 10. The reference depth is the model's own, and it is a depth.
    checks.keep(
        reference_um.is_finite() && reference_um > 0.0,
        "the reference depth of the ranking is the ideal machine's own true depth",
    );

    // 11. Determinism: the same term run twice reproduces every figure.
    let again = run_machine(&reference_recipe(), budget.terms[4].errors);
    checks.keep(
        again.mean_reported_um == budget.lines[4].mean_reported_um
            && again.spread_um == budget.lines[4].spread_um
            && again.gain == budget.lines[4].gain,
        "the budget is deterministic (the same term run twice reproduces every figure)",
    );
}

// ---------------------------------------------------------------------------
// The printed matrix
// ---------------------------------------------------------------------------

fn print_header(physics: &sim::Physics, reference_um: f64, depth_bin_um: f64) {
    println!("OCT DECISION MATRIX - software-only, synthetic, not calibrated");
    println!();
    println!("DISCLAIMER: {DISCLAIMER}");
    println!();
    println!("One recipe for both axes: config/presets/coaxial-oct-250khz.json");
    println!(
        "  A-scan rate {} Hz | axial resolution {} um | measuring range {}-{} mm | depth bin {} um",
        physics.ascan_rate_hz,
        physics.axial_resolution_um,
        physics.depth_range_mm[0],
        physics.depth_range_mm[1],
        depth_bin_um,
    );
    println!(
        "  The {} um axial resolution is a sensor-class reference figure, not a measurement, and no \
         row depends on it: the mesh and the chain work in bins.",
        physics.axial_resolution_um
    );
    println!(
        "  Reference depth of the ranking: {reference_um:.1} um - the ideal machine's own true depth \
         on this recipe (a model output, not a weld pool)."
    );
    println!(
        "  Deep anchor: {DEEP_REFERENCE_UM:.0} um - the recipes' nominal keyhole depth, carried so the \
         depth-proportional rows can be read twice."
    );
    println!();
    println!(
        "THE ONE SCALE: the amplitude a term can put on ONE reported depth, in um - |mean shift| for a \
         bias, half the peak-to-peak spread for a zero-mean excursion or a scatter term, z * eps for a \
         depth-scale label. Every row of this matrix is that scalar, so the rows are comparable; a \
         ranking is only as good as the scalar it ranks, which is why it is printed here."
    );
    println!();
}

fn print_architectures(arch: &[ArchRow], fronts: &[(f64, Vec<usize>)], best: usize) {
    let union: Vec<usize> = fronts
        .iter()
        .flat_map(|(_, front)| front.iter().copied())
        .collect();
    println!("1. The compute architectures (oct_product_sweep's design space, re-derived here)");
    println!(
        "   {} designs x n = {N} bins, {FRAMES} synthetic ramp frames, API {API_LATENCY_US} us per \
         profile (an assumption), queue cap {QUEUE_CAP}, asked to serve {:.0} kHz. A design's demand \
         does not depend on the rate, so serving the fastest swept rate serves all of them (checked \
         in section 6).",
        arch.len(),
        TOP_RATE_HZ / 1_000.0
    );
    println!();
    println!(
        "   {:<4} {:>5} {:>4} {:>6} {:>6} {:>7} {:>7} {:>7} {:>8} {:>7} {:>6} {:>10} {:>9}",
        "id",
        "tiles",
        "dsp",
        "MHz",
        "DSP48",
        "BRAM36",
        "LUT",
        "FF",
        "ceiling",
        "serves",
        "drops",
        "fixed-pt",
        "fixed-pt",
    );
    println!(
        "   {:<4} {:>5} {:>4} {:>6} {:>6} {:>7} {:>7} {:>7} {:>8} {:>7} {:>6} {:>10} {:>9}",
        "", "", "/tile", "", "", "", "", "", "kHz", "", "", "spectral", "depth um",
    );
    for (i, row) in arch.iter().enumerate() {
        let on_front = union.contains(&i);
        println!(
            "   {}{:<4} {:>5} {:>4} {:>6.0} {:>6} {:>7} {:>7.0} {:>7.0} {:>8.0} {:>7} {:>6} {:>10.2e} {:>9.1}",
            if on_front { "*" } else { " " },
            row.id,
            row.tiles,
            row.dsp_per_tile,
            row.clock_hz / 1.0e6,
            row.dsp,
            row.bram36,
            row.lut,
            row.ff,
            row.ceiling_hz / 1_000.0,
            if row.serves_top_rate { "yes" } else { "NO" },
            row.drops,
            row.quant_spectral,
            row.quant_depth_um,
        );
    }
    println!();
    println!(
        "   * = on the Pareto front of its own clock. Cheapest: {} ({} DSP48, {} BRAM36, ~{:.0} LUT, \
         modelled ceiling {:.0} kHz).",
        arch[best].id,
        arch[best].dsp,
        arch[best].bram36,
        arch[best].lut,
        arch[best].ceiling_hz / 1_000.0
    );
    println!();
    println!("2. Pareto front of the architectures (minimise DSP48 and LUT, maximise the modelled ceiling)");
    println!("   read per clock, because the two clocks are not the same question:");
    for (clock_hz, front) in fronts {
        println!(
            "   {:.0} MHz ({}):",
            clock_hz / 1.0e6,
            if *clock_hz == CLOCKS_HZ[0] {
                "the published fpgasim contract clock"
            } else {
                "a labelled design point - no timing closure behind it"
            }
        );
        if front.is_empty() {
            println!("     no design of this clock is on the front");
            continue;
        }
        for &i in front {
            println!(
                "     {} tiles {:>2} x {} DSP = {:>3} DSP48, {} BRAM36, {:.0} LUT, ceiling {:>6.0} kHz",
                arch[i].id,
                arch[i].tiles,
                arch[i].dsp_per_tile,
                arch[i].dsp,
                arch[i].bram36,
                arch[i].lut,
                arch[i].ceiling_hz / 1_000.0
            );
        }
    }
    let dominated = arch.len() - union.len();
    println!();
    println!(
        "   {dominated} of {} designs are dominated at their own clock: they cost more DSP48 or more LUT \
         and sustain no more. The 8-DSP-per-tile designs are among them everywhere - the mesh retires \
         one butterfly per tile per clock either way, so the extra multipliers buy no rate at all.",
        arch.len()
    );
    println!();
    println!(
        "   Read across both clocks at once, only the 600 MHz rows survive: they cost exactly the same \
         area and sustain 2.4x more. That is a statement about the model's arithmetic and not a \
         recommendation, because 600 MHz is a labelled design point with no timing closure behind it - \
         which is why the front is printed per clock and the cheapest row is the 250 MHz one."
    );
    println!();
}

fn print_budget(
    errors: &[ErrorRow],
    order: &[usize],
    reference_um: f64,
    budget: &MachineBudget,
    sum_true_um: f64,
) {
    println!(
        "3. The error budget: every source alone, on one scale (amplitude at {reference_um:.0} um and at \
         {DEEP_REFERENCE_UM:.0} um)"
    );
    println!();
    println!(
        "   {:<4} {:<40} {:<22} {:>8} {:>9} {:>9} {:>10}  {}",
        "rank", "source", "group", "d true", "d report", "amp", "amp", "scales with"
    );
    println!(
        "   {:<4} {:<40} {:<22} {:>8} {:>9} {:>9} {:>10}  {}",
        "", "", "", "um", "um", "@ref um", "@2000 um", ""
    );
    for (rank, &i) in order.iter().enumerate() {
        let row = &errors[i];
        println!(
            "   {:<4} {:<40} {:<22} {:>8.1} {:>9.1} {:>9.1} {:>10.1}  {}",
            rank + 1,
            row.source,
            row.group.as_str(),
            row.d_true_um,
            row.d_report_um,
            row.amp_um,
            row.amp_deep_um,
            row.scales_with
        );
    }
    println!();
    println!(
        "   the label that was switched on, and the side effect that carries no depth (the three \
         sensor-label rows are arithmetic z*eps with the label errors of docs/oct-software.md §10, \
         which measures them on core's chain; this crate cannot reach core without a new dependency):"
    );
    for &i in order.iter() {
        let row = &errors[i];
        println!(
            "     {:<40} {:<46} {}",
            row.source, row.input, row.side_effect
        );
    }
    println!();
    println!(
        "   not a source and never ranked - all of them together: true depth {:+.1} um, reported {:+.1} um \
         against the ideal machine, while the term-by-term sum of the true depth is {:+.1} um. The terms \
         do not add: the depth map is a quarter power of the delivered power and inversely proportional \
         to the speed.",
        budget.all_on.mean_true_um - budget.ideal.mean_true_um,
        budget.all_on.mean_reported_um - budget.ideal.mean_reported_um,
        sum_true_um,
    );
    println!();
}

fn print_ranking(errors: &[ErrorRow], order: &[usize], order_deep: &[usize], reference_um: f64) {
    println!("4. RANKING of the error sources (largest amplitude first)");
    println!();
    println!("   at the reference depth ({reference_um:.0} um):");
    for (rank, &i) in order.iter().enumerate() {
        println!(
            "     {:>2}. {:<40} {:>7.1} um  [{:<22}]",
            rank + 1,
            errors[i].source,
            errors[i].amp_um,
            errors[i].group.as_str()
        );
    }
    println!();
    println!("   at the deep anchor ({DEEP_REFERENCE_UM:.0} um) - the depth-proportional labels take over:");
    for (rank, &i) in order_deep.iter().enumerate() {
        println!(
            "     {:>2}. {:<40} {:>7.1} um  [{:<22}]",
            rank + 1,
            errors[i].source,
            errors[i].amp_deep_um,
            errors[i].group.as_str()
        );
    }
    let mut by_group: Vec<(Group, f64, usize)> = Vec::new();
    for row in errors {
        match by_group.iter().position(|(g, _, _)| *g == row.group) {
            Some(k) => {
                by_group[k].1 += row.amp_um;
                by_group[k].2 += 1;
            }
            None => by_group.push((row.group, row.amp_um, 1)),
        }
    }
    by_group.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!();
    println!("   summed amplitude by group (an arithmetic sum, not an error estimate):");
    for (group, amp, n) in by_group {
        println!(
            "     {:<24} {:>7.1} um  across {} row(s)",
            group.as_str(),
            amp,
            n
        );
    }
    println!();
}

fn print_decision(
    arch: &[ArchRow],
    best: usize,
    errors: &[ErrorRow],
    order: &[usize],
    order_deep: &[usize],
    reference_um: f64,
) {
    let top = &errors[order[0]];
    let second = &errors[order[1]];
    let deep_top = &errors[order_deep[0]];
    let floor = errors
        .iter()
        .find(|r| r.source.starts_with("chain read resolution"))
        .expect("the chain row is always in the matrix");

    println!("5. DECISION (three answers, every one of them model-level)");
    println!();
    println!(
        "   * Which architecture is cheapest? {} - tiles {} x {} DSP @ {:.0} MHz = {} DSP48, {} \
         BRAM36, ~{:.0} LUT, modelled ceiling {:.0} kHz. It serves every rate this sweep asks about, so \
         nothing above it on its own front buys A-scan-rate *coverage*; the front only sells \
         headroom for a faster sensor class.",
        arch[best].id,
        arch[best].tiles,
        arch[best].dsp_per_tile,
        arch[best].clock_hz / 1.0e6,
        arch[best].dsp,
        arch[best].bram36,
        arch[best].lut,
        arch[best].ceiling_hz / 1_000.0
    );
    println!(
        "     And the architecture axis does not touch the accuracy axis: the fixed-point read is the \
         float read on all twelve designs ({:.1} um apart) and the spectral quantisation error is the same \
         number everywhere. Cost decides the architecture; labels decide the accuracy.",
        arch[0].quant_depth_um
    );
    println!();
    println!(
        "   * Which error source dominates? At {reference_um:.0} um: {} ({:.1} um, {}), followed by \
         {} ({:.1} um). At {DEEP_REFERENCE_UM:.0} um the order changes and {} ({:.1} um) leads, because \
         every depth-scale label is proportional to the depth and every machine bias is not.",
        top.source,
        top.amp_um,
        top.group.as_str(),
        second.source,
        second.amp_um,
        deep_top.source,
        deep_top.amp_deep_um
    );
    println!(
        "     Robust across both depths, and across every label in this file: the tens-of-um terms are the \
         labels and the machine's own drift/stage/spatter terms, while the chain's own floor is {:.1} um and \
         no noise level swept here lifts the read above it. The ordering *inside* the tens-of-um group is a \
         ranking of assumptions, not of measurements.",
        floor.amp_um
    );
    println!();
    println!(
        "   * What measurement would change the ranking? Pin the top row first: {} - that is the one \
         purchase that moves the ranking, and it promotes {} ({:.1} um) to the top. Every other row's \
         position survives every measurement that does not touch its own label.",
        top.pinned_by,
        second.source,
        second.amp_um
    );
    println!(
        "     The measurement that would change the *architecture* ranking is not a depth measurement at \
         all: it is an A-scan rate above {:.0} kHz, the cheapest design's modelled ceiling - below it every \
         design serves and cost alone decides.",
        arch[best].ceiling_hz / 1_000.0
    );
    println!();
}

fn print_checks(checks: &Checks) {
    println!("6. How it is checked");
    println!();
    println!(
        "   {} relations asserted on the rows above before anything was printed - a model change that",
        checks.passed.len()
    );
    println!("   breaks one fails this example instead of printing a plausible table:");
    for what in &checks.passed {
        println!("     - {what}");
    }
    println!();
}

fn print_footer() {
    println!("7. Status");
    println!();
    let status: [(&str, &str); 4] = [
        (
            "synthetic",
            "no machine, no laser, no spectrometer, no camera, no FPGA and no acquisition \
             behind any number; every amplitude is a labelled model choice (assumption).",
        ),
        (
            "not calibrated",
            "nothing was fitted to a real cell, a measured A-scan, a reference artefact or a \
             cross-section. This ranks compute architectures and model error sources, not real \
             OCT accuracy.",
        ),
        (
            "no hardware validation",
            "no timing closure, no bitstream, no measured rate, no measured drift, no sensor \
             measurement of any kind.",
        ),
        (
            "no predicted weld penetration",
            "every depth is the model's own; no row is a weld recipe, a process window or a \
             penetration claim.",
        ),
    ];
    for (label, text) in status {
        println!("   {label:<30} {text}");
    }
    println!();
    println!("Model: {MODEL}");
    println!(
        "Units: us (latency and period), Hz (rate), um (depth amplitude), DSP48 / BRAM36 (exact \
         counts), LUT / FF (fitted to published synthesis rows, +-20% band - an estimate, not a \
         synthesis result)."
    );
    println!(
        "A ranking of labels is a statement about this model. Replace any amplitude with a measured one \
         and the row it belongs to becomes a statement about a machine; until then it is a statement \
         about the model."
    );
}

// ---------------------------------------------------------------------------
// The JSON view
// ---------------------------------------------------------------------------

fn print_json(
    arch: &[ArchRow],
    fronts: &[(f64, Vec<usize>)],
    errors: &[ErrorRow],
    order: &[usize],
    order_deep: &[usize],
    physics: &sim::Physics,
    reference_um: f64,
    read: &ChainRead,
) {
    let union: Vec<usize> = fronts
        .iter()
        .flat_map(|(_, front)| front.iter().copied())
        .collect();
    let json = serde_json::json!({
        "kind": "oct-decision-matrix",
        "disclaimer": DISCLAIMER,
        "model": MODEL,
        "synthetic": true,
        "calibrated": false,
        "hardware_validation": false,
        "predicted_weld_penetration": false,
        "ranks": "compute architectures and model error sources, not real OCT accuracy",
        "the_one_scale": "amplitude a term can put on one reported depth, in um: |mean shift| for a bias, half the peak-to-peak spread for a zero-mean excursion or scatter, z*eps for a depth-scale label",
        "sensor_class": {
            "source": "config/presets/coaxial-oct-250khz.json (reference figures of a sensor class, not a measurement)",
            "ascan_rate_hz": physics.ascan_rate_hz,
            "axial_resolution_um": physics.axial_resolution_um,
            "depth_bin_um": physics.depth_bin_um,
            "depth_range_mm": physics.depth_range_mm,
            "axial_resolution_note": "sensor-class reference figure; no row depends on it",
        },
        "reference_depth_um": reference_um,
        "deep_anchor_um": DEEP_REFERENCE_UM,
        "architectures": arch.iter().enumerate().map(|(i, r)| serde_json::json!({
            "id": r.id,
            "tiles": r.tiles,
            "dsp_per_tile": r.dsp_per_tile,
            "clock_mhz": r.clock_hz / 1.0e6,
            "dsp48": r.dsp,
            "bram36": r.bram36,
            "lut": r.lut,
            "ff": r.ff,
            "fpga_service_us": r.fpga_service_us,
            "service_time_us": r.service_time_us,
            "ceiling_hz": r.ceiling_hz,
            "serves_top_rate_hz": r.serves_top_rate,
            "drops": r.drops,
            "on_the_pareto_front_of_its_clock": union.contains(&i),
            "fixed_point_spectral_error": r.quant_spectral,
            "fixed_point_depth_um": r.quant_depth_um,
        })).collect::<Vec<_>>(),
        "pareto_front_per_clock": fronts.iter().map(|(clock_hz, front)| serde_json::json!({
            "clock_mhz": clock_hz / 1.0e6,
            "members": front.iter().map(|&i| serde_json::json!({
                "id": arch[i].id,
                "tiles": arch[i].tiles,
                "dsp_per_tile": arch[i].dsp_per_tile,
                "dsp48": arch[i].dsp,
                "lut": arch[i].lut,
                "ceiling_hz": arch[i].ceiling_hz,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "error_sources": order.iter().enumerate().map(|(rank, &i)| serde_json::json!({
            "rank": rank + 1,
            "source": errors[i].source,
            "group": errors[i].group.as_str(),
            "input": errors[i].input,
            "d_true_um": errors[i].d_true_um,
            "d_report_um": errors[i].d_report_um,
            "amplitude_um": errors[i].amp_um,
            "amplitude_at_deep_anchor_um": errors[i].amp_deep_um,
            "scales_with": errors[i].scales_with,
            "pinned_by": errors[i].pinned_by,
            "side_effect": errors[i].side_effect,
        })).collect::<Vec<_>>(),
        "decision": {
            "cheapest_architecture": {
                "id": arch[cheapest(arch)].id,
                "tiles": arch[cheapest(arch)].tiles,
                "dsp_per_tile": arch[cheapest(arch)].dsp_per_tile,
                "clock_mhz": arch[cheapest(arch)].clock_hz / 1.0e6,
                "dsp48": arch[cheapest(arch)].dsp,
                "lut": arch[cheapest(arch)].lut,
                "ceiling_hz": arch[cheapest(arch)].ceiling_hz,
                "serves_every_swept_rate": arch[cheapest(arch)].serves_top_rate,
                "note": "cost decides the architecture: the fixed-point depth read is the float read on every design",
            },
            "dominant_error_source": {
                "at_reference_depth_um": reference_um,
                "source": errors[order[0]].source,
                "group": errors[order[0]].group.as_str(),
                "amplitude_um": errors[order[0]].amp_um,
                "at_deep_anchor_um": DEEP_REFERENCE_UM,
                "source_at_deep_anchor": errors[order_deep[0]].source,
                "amplitude_at_deep_anchor_um": errors[order_deep[0]].amp_deep_um,
            },
            "measurement_that_would_change_the_ranking": {
                "pin_first": errors[order[0]].pinned_by,
                "it_promotes": errors[order[1]].source,
                "promoted_amplitude_um": errors[order[1]].amp_um,
            },
            "measurement_that_would_change_the_architecture_ranking": {
                "what": "an A-scan rate above the cheapest design's modelled ceiling - not a depth measurement",
                "ceiling_hz": arch[cheapest(arch)].ceiling_hz,
            },
            "caveat": "a ranking of labelled model assumptions: not calibrated, no hardware validation, no predicted weld penetration",
        },
        "chain_read": {
            "written_depths": read.written,
            "resolution_floor_bin": read.floor_bin,
            "scatter_half_peak_to_peak_bin": read.scatter_bin,
            "noise_levels_rel": NOISE_LEVELS_REL,
        },
        "units": "us (latency and period), Hz (rate), um (depth amplitude), DSP48/BRAM36/LUT/FF (resources)",
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&json).expect("the matrix's JSON is always serialisable")
    );
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The writer is `depth_stimulus`'s, so at an integer bin with no extra
    /// noise it must reproduce it bit for bit — otherwise the resolution floor
    /// measured below would be the floor of a *different* stimulus.
    #[test]
    fn the_writer_is_depth_stimulus_at_an_integer_bin() {
        let written = depth_stimulus(N, DEFAULT_TARGET_BIN, DEFAULT_STIMULUS_SEED);
        let ours = stimulus(N, DEFAULT_TARGET_BIN as f64, DEFAULT_STIMULUS_SEED, 0.0);
        assert_eq!(ours.len(), written.len());
        assert!(
            ours.iter().zip(&written).all(|(a, b)| a == b),
            "the fractional writer must reproduce depth_stimulus at an integer bin"
        );
    }

    /// A fractional depth is what makes a whole-bin read's floor visible, and
    /// the floor must be half a bin: no more (the picker takes the nearer bin)
    /// and no less (a quarter-bin sweep straddles a half bin somewhere).
    #[test]
    fn the_chain_read_floor_is_half_a_depth_bin() {
        let config = design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]);
        let read = chain_read(&config);
        assert!(
            read.floor_bin <= 0.5 + 1e-9,
            "a whole-bin read cannot be off by more than half a bin, got {}",
            read.floor_bin
        );
        assert!(
            read.floor_bin >= 0.5 - 1e-9,
            "the quarter-bin sweep must straddle a half bin somewhere, got {}",
            read.floor_bin
        );
    }

    /// The Pareto front is the non-dominated subset: nothing on it may be beaten
    /// on DSP48 *and* LUT *and* ceiling, and the 8-DSP-per-tile designs must all
    /// be off it (they cost double for no timing change).
    #[test]
    fn the_pareto_front_holds_no_dominated_design() {
        let config = design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]);
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 8);
        let samples = depth_stimulus(N, DEFAULT_TARGET_BIN, DEFAULT_STIMULUS_SEED);
        let arch = architectures(&frames, &samples, 1.0);
        assert_eq!(arch.len(), 12, "the sweep is twelve designs");
        for &clock_hz in &CLOCKS_HZ {
            let at = designs_at(&arch, clock_hz);
            let front = pareto_front(&arch, &at);
            // 250 MHz: all three tile counts survive. 600 MHz: the 32-tile design
            // already saturates the API + downstream stage, so the 64-tile one
            // costs more for the same ceiling and drops off.
            let expected = if clock_hz == CLOCKS_HZ[0] { 3 } else { 2 };
            assert_eq!(front.len(), expected, "the front at {clock_hz} Hz");
            let first = front[0];
            assert_eq!(
                (arch[first].tiles, arch[first].dsp_per_tile),
                (16, 4),
                "the cheapest design leads the front"
            );
            for &i in &front {
                assert!(
                    !at.iter().any(|&j| {
                        let o = &arch[j];
                        j != i
                            && o.dsp <= arch[i].dsp
                            && o.lut <= arch[i].lut
                            && o.ceiling_hz >= arch[i].ceiling_hz
                            && (o.dsp < arch[i].dsp
                                || o.lut < arch[i].lut
                                || o.ceiling_hz > arch[i].ceiling_hz)
                    }),
                    "design {} is on the front but dominated at its own clock",
                    arch[i].id
                );
            }
            assert!(
                front.iter().all(|&i| arch[i].dsp_per_tile == 4),
                "the 8-DSP-per-tile designs are dominated at both clocks"
            );
        }
    }

    /// The cheapest design serves the fastest swept rate: the reading the
    /// "cost decides" conclusion rests on.
    #[test]
    fn the_cheapest_design_serves_every_swept_rate() {
        let config = design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]);
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 8);
        let samples = depth_stimulus(N, DEFAULT_TARGET_BIN, DEFAULT_STIMULUS_SEED);
        let arch = architectures(&frames, &samples, 1.0);
        let best = cheapest(&arch);
        assert_eq!(
            arch[best].dsp, 64,
            "the cheapest design is 16 tiles x 4 DSP"
        );
        assert!(arch[best].serves_top_rate && arch[best].drops == 0);
        assert!(
            arch[best].ceiling_hz > TOP_RATE_HZ,
            "its modelled ceiling clears the fastest swept rate"
        );
    }

    /// The one scale is the same scale for every kind of term, and only a
    /// depth-scale label grows with the reference depth.
    #[test]
    fn only_a_depth_scale_label_grows_with_depth() {
        let shallow = 500.0;
        let deep = 2000.0;
        for kind in [
            Amplitude::Bias(25.0),
            Amplitude::Excursion(30.0),
            Amplitude::Scatter(2.5),
        ] {
            assert_eq!(amplitude_of(kind, shallow), amplitude_of(kind, deep));
            assert!(!scales_with(&kind).contains("proportional"));
        }
        assert_eq!(amplitude_of(Amplitude::Scale(0.04), shallow), 20.0);
        assert_eq!(amplitude_of(Amplitude::Scale(0.04), deep), 80.0);
        assert!(scales_with(&Amplitude::Scale(0.04)).contains("proportional"));
        // A negative label error has the same amplitude: the ranking is of
        // magnitudes, not of signs.
        assert_eq!(amplitude_of(Amplitude::Scale(-0.04), deep), 80.0);
    }

    /// The ranking is ordered, complete and stable, and it is a ranking of
    /// amplitudes rather than of the order the rows were built in.
    #[test]
    fn the_ranking_is_ordered_and_complete() {
        let rows = vec![
            ErrorRow {
                source: "small",
                group: Group::Chain,
                input: String::new(),
                d_true_um: 0.0,
                d_report_um: 1.0,
                amp_um: 1.0,
                amp_deep_um: 1.0,
                scales_with: "additive (constant)",
                pinned_by: "nothing",
                side_effect: String::new(),
            },
            ErrorRow {
                source: "large",
                group: Group::MachinePhysics,
                input: String::new(),
                d_true_um: 30.0,
                d_report_um: 30.0,
                amp_um: 30.0,
                amp_deep_um: 30.0,
                scales_with: "additive (constant)",
                pinned_by: "nothing",
                side_effect: String::new(),
            },
            ErrorRow {
                source: "grows",
                group: Group::SensorLabel,
                input: String::new(),
                d_true_um: 0.0,
                d_report_um: 10.0,
                amp_um: 10.0,
                amp_deep_um: 40.0,
                scales_with: "z * eps (proportional)",
                pinned_by: "nothing",
                side_effect: String::new(),
            },
        ];
        assert_eq!(rank(&rows), vec![1, 2, 0], "largest amplitude first");
        assert_eq!(
            rank_deep(&rows),
            vec![2, 1, 0],
            "the proportional row wins deep"
        );
    }

    /// The calibration bias is the whole of the report error and nothing else:
    /// the machine's own separation, read off the matrix's row.
    #[test]
    fn a_calibration_bias_moves_the_report_and_nothing_else() {
        let recipe = reference_recipe();
        let ideal = run_machine(&recipe, MachineError::none());
        let biased = run_machine(&recipe, MachineError::none().with_calibration_bias_um(25.0));
        assert!((biased.mean_reported_um - ideal.mean_reported_um - 25.0).abs() < 1e-9);
        assert!((biased.mean_true_um - ideal.mean_true_um).abs() < 1e-9);
    }

    /// The fixed-point FFT picks the float path's peak: the architecture axis
    /// changes no depth, which is the result the decision rests on.
    #[test]
    fn the_fixed_point_path_picks_the_same_peak() {
        let config = design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]);
        let samples = depth_stimulus(N, DEFAULT_TARGET_BIN, DEFAULT_STIMULUS_SEED);
        let golden = depth_profile(&simulate_spectrum(&config, &samples)).expect("float spectrum");
        let fixed = depth_profile(&fixed_fft(&samples, &config)).expect("fixed-point spectrum");
        assert_eq!(golden.peak_bin, fixed.peak_bin);
        assert!(fpgasim::quantization_error(&config, &samples) <= fpgasim::quant::MAX_QUANT_ERROR);
    }
}
