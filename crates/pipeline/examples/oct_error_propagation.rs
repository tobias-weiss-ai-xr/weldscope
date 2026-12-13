//! **OCT error propagation** — four virtual-OCT sensor errors, pushed through
//! the whole station loop, and what each one moves.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_error_propagation
//! ```
//!
//! **Synthetic A-scans. Software-in-the-loop. Not calibrated. Not measurement
//! uncertainty. No hardware validation. No predicted weld penetration.**
//!
//! # The question this example answers
//!
//! `docs/oct-software.md` §10 sweeps the *sensor's* labels on a bench and
//! reports how far the recovered depth moves. That is the cheap half of the
//! question. A station does not act on a recovered depth: it acts on a
//! **reported** depth, a **class** and a **control action**, and it is judged on
//! KPIs — in-tolerance fraction, dark fraction, saturation, confidence. So this
//! example takes four sensor errors, injects each into the same station loop
//! `oct_station_e2e` closes, and reports what arrives at the other end: the
//! depth estimate, the classifier's verdict, the law's action, the actuator's
//! clamps and the KPIs.
//!
//! ```text
//!   ┌───────────────────────────────────────────────────────────────────┐
//!   │ PLANT  pipeline::Plant (the repo's empirical depth map)           │
//!   │   answers the delivered power with a keyhole depth in um          │
//!   └───────────────▲───────────────────────────┬───────────────────────┘
//!      delivered W, │                           │ true depth um
//!      mm/s         │                           ▼
//!   ┌───────────────┴────────────┐   ┌───────────────────────────────────┐
//!   │ ACTUATOR  sim::Actuator     │   │ ERROR INJECTION (this file)       │
//!   │  24 ms lag, -30 W offset,   │   │  1 k-grid misalignment: dk scale  │
//!   │  +-20 % band, 130 W step    │   │  2 k-grid nonlinearity: quadratic │
//!   └───────────────▲────────────┘   │  3 sample noise                    │
//!                   │                │  4 calibration bias (um, on the    │
//!                   │                │    reported number only)           │
//!                   │                │  x depth-bin quantisation (um/bin) │
//!                   │                └───────────────┬───────────────────┘
//!                   │                                │ one synthetic A-scan
//!                   │                                │ (n = 256 k-samples)
//!                   │                                ▼
//!                   │                ┌───────────────────────────────────┐
//!                   │                │ CHAIN  pipeline::run_pipeline      │
//!                   │                │  fpgasim mesh FFT -> depth profile │
//!                   │                │  -> 80-frame features -> ai/weights│
//!                   │                └───────────────┬───────────────────┘
//!                   │                                │ peak bin, peak amp, class,
//!                   │                                │ confidence, drops
//!                   │                                ▼
//!                   │                ┌───────────────────────────────────┐
//!                   └────────────────│ LAW  fpgasim::control::step        │
//!                                    │  once per 80-A-scan control window │
//!                                    └───────────────────────────────────┘
//! ```
//!
//! The page that reads these tables is `docs/oct-error-propagation.md`; the
//! loop is `docs/oct-station-e2e.md`'s, with the sensor's error knobs added.
//!
//! One turn of that loop per **control window** — [`chain::WINDOW`] = 80
//! A-scans, 320 µs of seam at the preset's 250 kHz. Every run uses the **same
//! seam, the same plant, the same setpoint, the same noise seed and the same
//! controller**; only the sensor model changes, so a difference between two
//! rows is the sensor error's doing and nothing else.
//!
//! # The four errors, and the fifth thing that is not one
//!
//! | Axis | What is varied | Levels | Kind |
//! |---|---|---|---|
//! | k-grid misalignment | the spectrometer's k-step against the k-step the processing assumes: a relative scale error `eps` on `dk`, so a reflector at `z` returns at `z·(1+eps)` | −2 % … +2 % | `assumption` (a synthetic spectrometer) |
//! | k-grid nonlinearity | a quadratic term `nu` on the k-grid, i.e. the chirp a real k-linearisation leaves behind: the reflector's frequency sweeps `±nu·z` bins across the band | 0 % … 10 % | `assumption` |
//! | noise | Gaussian sample noise on the interferogram, as a fraction of the keyhole's amplitude | 0.1 % … 200 % | `assumption` |
//! | calibration bias | a constant added to the **reported** depth in µm — exactly `sim::MachineError::calibration_bias_um`'s definition, "the reported number only" | −320 … +320 µm | `assumption` |
//! | depth-bin quantisation | µm per depth bin of the chain's axis. **Not an error**: it is the sensor's own resolution, and the k-grid is *derived* from it (`dz = π / (n_g Δk N)`), so a finer bin is a narrower imaged range | 4, 8, 16, 32 µm | `derived` |
//!
//! Every level is a **labelled model choice** typed into this file: no
//! spectrometer was calibrated to produce it, no detector was measured, and no
//! cross-section was compared with anything.
//!
//! # What this is not
//!
//! * **Synthetic.** Every A-scan is written by a model in this file from a
//!   k-grid, a source envelope and three reflectors. No recording, no measured
//!   interferogram and no real sensor data is read, replayed or imitated.
//! * **A diagnostic of model choices, not a calibration.** Nothing is fitted to
//!   anything, no reference artefact enters, no label is identified from data.
//!   The sweep says *"if the label is wrong by this much, that KPI moves by that
//!   much"*; it does not say what the label's error **is**, because nothing here
//!   is calibrated — it is **not calibrated**.
//! * **Not measurement uncertainty.** Each row is one deterministic run at one
//!   stated label error: no probability, no coverage, no degrees of freedom, no
//!   distribution. The scatter column is the spread of one run's A-scans, a
//!   *model output* and **not measurement uncertainty** of any instrument.
//! * **No predicted weld penetration.** The depths are a model's keyhole depths
//!   on a synthetic seam. Nothing here says how deep any weld goes, and the
//!   repository's **no predicted weld penetration** rule is unchanged.
//! * **Not a station design.** No cycle time, no throughput, no scrap rate.
//! * **No hardware validation.** No spectrometer, no camera, no light source, no
//!   sample arm, no FPGA, no acquisition, no laser and no weld stands behind any
//!   number this prints.

use std::path::Path;
use std::time::Instant;

use chain::{CLASSES, WARMUP, WINDOW};
use fpgasim::control::{self, ControlAction, GAIN_PER_BIN, MAX_ADJUST};
use fpgasim::DepthProfile;
use pipeline::{
    reference_recipe, run_pipeline, LoopConfig, Plant, Scenario, LOOP_DEPTH_BIN_UM, LOOP_MESH_N,
};
use sim::{Actuator, Joint, Sources, DEFAULT_SECONDARY_AMP, DEFAULT_SURFACE_AMP};

// ---------------------------------------------------------------------------
// Inputs: the seam, and the labelled model choices of this file
// ---------------------------------------------------------------------------

/// The seam every run welds: the repo's own machine-error scenario, whose
/// spatter (60 µm at 1.2 kHz, `spatter.excursion_amp_um` /
/// `spatter.osc_freq_hz`, both `assumption`) is the **only** disturbance this
/// example keeps. A stimulus, not a weld schedule: it is here so the chain has a
/// moving depth to classify, and it is held fixed across every run.
const SCENARIO: &str = "machine-error";

/// Control windows per run. 24 windows = 1920 A-scans = 7.68 ms of seam, which
/// is 0.32 of the laser's 24 ms time constant: enough for the actuator to move
/// and for the loop's answer to reach the plant, and cheap enough to run 27
/// times. **A labelled choice**, and a real limit — see the caveat on the
/// laser's lag.
const WINDOWS: usize = 24;

/// Group refractive index of the path the OCT beam travels: **1.0, air** — the
/// plume's index is not modelled, so the depth axis is geometric. It enters the
/// k-grid through `dz = π / (n_g Δk N)`, which is where a real instrument's
/// index would enter too. **A labelled choice**, not a weld-pool measurement.
const GROUP_INDEX: f64 = 1.0;

/// Centre wavelength the k-grid is quoted at, in nm: the middle of the preset's
/// 820–860 nm class band (`config/presets/coaxial-oct-250khz.json`). The band
/// the grid actually spans is printed next to it.
const CENTRE_WAVELENGTH_NM: f64 = 840.0;

/// A peak below this fraction of the bench's own full return is the detector
/// floor and not a depth. The rule and the fraction are `pipeline`'s own
/// (`MIN_MEASURABLE_FRACTION`), restated here because it is not exported.
const MIN_MEASURABLE_FRACTION: f64 = 0.01;

/// An A-scan whose reported depth sits further than this many **depth bins**
/// from the depth the A-scan was written at carries a wrong depth: the KPI that
/// separates "the report moved" from "the report is about another reflector".
/// Two bins is one bin either side of the quantisation's own half bin.
/// **A labelled choice** of this file, not a tolerance of any joint.
const WRONG_BINS: f64 = 2.0;

/// The command sits "at the band edge" when it is within this many watts of the
/// actuator's published band: 1 W out of a 260 W band.
const BAND_EDGE_W: f64 = 1.0;

/// Windows between two rows of the nominal trace.
const TRACE_STRIDE: usize = 4;

/// Seed of the noise source. **Common random numbers**: every level draws the
/// same standard-normal deviates at the same k-sample, so a difference between
/// two rows is the level's doing and not the seed's.
const NOISE_SEED: u64 = 0x0C7E_2026;

/// What this example is, printed once above the tables and once at the end.
const DISCLAIMER: &str = "diagnostic of labelled model choices on synthetic A-scans — not \
                          calibrated, not measurement uncertainty, no hardware validation, no \
                          predicted weld penetration, not real sensor data";

const PI: f64 = std::f64::consts::PI;
const TAU: f64 = std::f64::consts::TAU;

/// Repository root, resolved from this crate's manifest directory so the run
/// finds its config no matter which directory it is started from.
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

// ---------------------------------------------------------------------------
// The sensor model: four error knobs and the depth bin they act on
// ---------------------------------------------------------------------------

/// The virtual OCT's sensor model: the depth bin its axis is quantised in, and
/// the four errors this example propagates.
///
/// Every field is a **labelled model choice** (`assumption`), except the depth
/// bin, which is the loop's own published constant (`derived`). The nominal
/// value of each knob is the one the station's other pages run on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sensor {
    /// µm per depth bin of the chain's depth axis. The k-grid is derived from
    /// it, so this knob trades resolution against imaged range.
    depth_bin_um: f64,
    /// Relative error of the spectrometer's k-step against the k-step the
    /// processing assumes: `dk_true = dk_assumed · (1 + eps)`. A reflector at
    /// depth `z` then returns at `z · (1 + eps)` — a depth **scale** error.
    dk_scale_frac: f64,
    /// Quadratic nonlinearity of the k-grid, as a fraction of the band: the
    /// reflector's frequency sweeps `± nu · z` depth bins across the band, so
    /// its return is smeared over that width and its peak drops.
    k_skew_frac: f64,
    /// Gaussian sample noise on the interferogram, as a fraction of the
    /// keyhole's amplitude.
    noise_rel: f64,
    /// Constant added to the **reported** depth, in µm. `sim::MachineError`'s
    /// own definition: it moves the reported number and no physical quantity.
    calibration_bias_um: f64,
}

impl Sensor {
    /// The sensor every other page of the repository runs on: the loop's own
    /// 8 µm bin, an aligned k-grid, 1 % sample noise (the level
    /// `oct_station_e2e` runs on, half the 2 % of
    /// `fpgasim::control::depth_stimulus`) and no calibration bias.
    fn nominal() -> Self {
        Self {
            depth_bin_um: f64::from(LOOP_DEPTH_BIN_UM),
            dk_scale_frac: 0.0,
            k_skew_frac: 0.0,
            noise_rel: 0.01,
            calibration_bias_um: 0.0,
        }
    }

    /// This sensor with a different depth bin, everything else held.
    fn with_depth_bin_um(self, um: f64) -> Self {
        Self {
            depth_bin_um: um,
            ..self
        }
    }

    /// This sensor with a k-step scale error, everything else held.
    fn with_dk_scale_frac(self, eps: f64) -> Self {
        Self {
            dk_scale_frac: eps,
            ..self
        }
    }

    /// This sensor with a k-grid nonlinearity, everything else held.
    fn with_k_skew_frac(self, nu: f64) -> Self {
        Self {
            k_skew_frac: nu,
            ..self
        }
    }

    /// This sensor with a different sample-noise level, everything else held.
    fn with_noise_rel(self, noise: f64) -> Self {
        Self {
            noise_rel: noise,
            ..self
        }
    }

    /// This sensor with a calibration bias on the reported depth, everything
    /// else held.
    fn with_calibration_bias_um(self, um: f64) -> Self {
        Self {
            calibration_bias_um: um,
            ..self
        }
    }

    /// The same bench with the k-grid aligned and the noise off: the A-scan the
    /// dark rule's full return is measured on, so the rule's scale is the
    /// **bench's** and not the error's.
    fn aligned_and_noise_free(self) -> Self {
        Self {
            dk_scale_frac: 0.0,
            k_skew_frac: 0.0,
            noise_rel: 0.0,
            ..self
        }
    }

    /// Whether every knob is finite and physically usable: a non-positive depth
    /// bin has no k-grid, and a non-finite error has no meaning.
    fn validate(&self) {
        assert!(
            self.depth_bin_um.is_finite() && self.depth_bin_um > 0.0,
            "the sensor needs a positive depth bin in um, got {}",
            self.depth_bin_um
        );
        for (name, value) in [
            ("dk_scale_frac", self.dk_scale_frac),
            ("k_skew_frac", self.k_skew_frac),
            ("noise_rel", self.noise_rel),
            ("calibration_bias_um", self.calibration_bias_um),
        ] {
            assert!(
                value.is_finite(),
                "the sensor's {name} must be finite, got {value}"
            );
        }
        assert!(
            self.noise_rel >= 0.0,
            "the sensor's noise_rel must be non-negative, got {}",
            self.noise_rel
        );
        assert!(
            self.dk_scale_frac > -1.0,
            "a k-step scale error of -100 % or worse has no k-grid, got {}",
            self.dk_scale_frac
        );
    }

    /// The k-step the processing assumes, in rad/µm: **derived** from the depth
    /// bin, the group index and the transform length, `dz = π / (n_g Δk N)`.
    fn dk_per_um(&self, n: usize) -> f64 {
        PI / (GROUP_INDEX * self.depth_bin_um * n as f64)
    }

    /// The wavelength band the assumed k-grid spans at the centre wavelength, in
    /// nm. **Derived** from `Δk = dk/dλ · Δλ`, printed and never used twice.
    fn band_nm(&self, n: usize) -> (f64, f64) {
        let lam_m = CENTRE_WAVELENGTH_NM * 1.0e-9;
        let dk_per_m = self.dk_per_um(n) * 1.0e6;
        let span_m = dk_per_m * n as f64 * lam_m * lam_m / TAU;
        let half_nm = span_m * 1.0e9 / 2.0;
        (
            CENTRE_WAVELENGTH_NM - half_nm,
            CENTRE_WAVELENGTH_NM + half_nm,
        )
    }

    /// Bins the profile can image: a real-valued A-scan carries `n/2`
    /// independent bins, and the legacy chain's own ceiling is `0.45·n`.
    fn range_bins(&self, n: usize) -> f64 {
        n as f64 * 0.45
    }

    /// Imaged depth range in µm: `range_bins · dz`.
    fn range_um(&self, n: usize) -> f64 {
        self.range_bins(n) * self.depth_bin_um
    }
}

// ---------------------------------------------------------------------------
// Deterministic noise: an LCG + Box-Muller, so the bench needs no dependency
// and the same numbers come out on every run
// ---------------------------------------------------------------------------

/// A deterministic standard-normal source: the same LCG the repo's other benches
/// use (`fpgasim::control::depth_stimulus`, `oct_station_e2e`), so a run
/// reproduces bit for bit and two levels differ only where the level says so.
struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    /// Uniform deviate in `[0, 1)`.
    fn unit(&mut self) -> f64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.state >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Standard normal deviate (Box-Muller).
    fn gauss(&mut self) -> f64 {
        let u1 = self.unit().max(1e-12);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos()
    }
}

// ---------------------------------------------------------------------------
// The virtual OCT: one synthetic A-scan per call, on the sensor's own k-grid
// ---------------------------------------------------------------------------

/// The virtual OCT bench: writes the spectral interferogram of a keyhole bottom
/// on the **sensor model's** k-grid, in software.
///
/// **Not a spectrometer.** The grid is explicit, but its nonlinearity is one
/// quadratic term (a real k-linearisation residual is measured, not analytic);
/// the source envelope is a Hann window (a real source's is roughly Gaussian);
/// there is no sensitivity roll-off, no dispersion, no plume attenuation and no
/// group index beyond air. What it does have is the three reflectors of `sim`'s
/// reactive A-scan, in `k` instead of in depth: a reflector at depth bin `z` is
/// a cosine of `z` cycles per transform on the **assumed** grid, so the chain's
/// FFT returns it at the bin it was written at — unless the sensor model says
/// otherwise, which is the whole point.
struct VirtualOct {
    /// k-samples per A-scan (the chain's transform length).
    n: usize,
    /// The sensor model whose errors this bench writes.
    sensor: Sensor,
    /// Cycles per transform of a reflector **one depth bin** deep, at every
    /// k-sample. This *is* the k-grid, in the units the FFT sees: `i/n` for an
    /// aligned grid, `((1+eps)·i + nu·(i−n/2)²/n)/n` for this sensor model.
    cycles: Vec<f64>,
    /// Noise source, one sample per k-sample.
    noise: Lcg,
}

impl VirtualOct {
    /// A bench for a chain whose transform length is `n`, writing the sensor
    /// model `sensor`. Panics on a transform length that is not a power of two —
    /// the chain's own contract.
    fn new(n: usize, sensor: Sensor, seed: u64) -> Self {
        assert!(
            n.is_power_of_two() && n >= 32,
            "the virtual OCT needs a power-of-two transform length >= 32, got {n}"
        );
        sensor.validate();
        let nf = n as f64;
        let cycles: Vec<f64> = (0..n)
            .map(|i| {
                let fi = i as f64;
                ((1.0 + sensor.dk_scale_frac) * fi
                    + sensor.k_skew_frac * (fi - nf / 2.0).powi(2) / nf)
                    / nf
            })
            .collect();
        VirtualOct {
            n,
            sensor,
            cycles,
            noise: Lcg::new(seed),
        }
    }

    /// Write one A-scan: the spectral interferogram of a keyhole bottom at
    /// `shown_um`, in `n` real k-samples, plus `true` when the reflector had to
    /// be clamped to the imaged range.
    ///
    /// ```text
    /// x[i] = ( cos(2 pi z c[i])                     <- keyhole bottom
    ///         + 0.25                                 <- workpiece surface
    ///         + 0.15 cos(2 pi 2z c[i])               <- second surface
    ///         + noise_rel * N(0,1) ) * hann(i/n)
    /// ```
    ///
    /// * `z = shown_um / dz`, clamped to `[1, 0.45·n]`: a keyhole deeper than
    ///   the profile extends has no bin to live in, so it is **dropped, not
    ///   aliased** back in as a ghost peak — and the clamp is reported, because a
    ///   clamped depth is a saturated depth and not a measured one.
    /// * `c[i]` is the k-grid above. An aligned grid puts the reflector at bin
    ///   `z`; a k-step error puts it at `z·(1+eps)`; a nonlinearity chirps it
    ///   over `±nu·z` bins and spends its peak.
    /// * The **surface at bin 0 is not chirped**: a reflector at zero depth has
    ///   no frequency to chirp. That one line of the model is what makes the
    ///   strong-nonlinearity row of the printout go *wrong* rather than go
    ///   *dark*, and it is `sim`'s own three-reflector model, not an addition.
    fn ascan(&mut self, shown_um: f64) -> (Vec<f64>, bool) {
        let n = self.n;
        let dz = self.sensor.depth_bin_um;
        let range = self.sensor.range_bins(n);
        let asked = shown_um / dz;
        let z = asked.clamp(1.0, range);
        let clamped = asked > range;
        let surface = f64::from(DEFAULT_SURFACE_AMP);
        let secondary = f64::from(DEFAULT_SECONDARY_AMP);
        let secondary_imaged = 2.0 * z < n as f64 * 0.5;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / n as f64;
            let hann = 0.5 * (1.0 - (TAU * t).cos());
            let cycles = self.cycles[i];
            let mut v = (TAU * z * cycles).cos() + surface;
            if secondary_imaged {
                v += secondary * (TAU * 2.0 * z * cycles).cos();
            }
            out.push((v + self.sensor.noise_rel * self.noise.gauss()) * hann);
        }
        (out, clamped)
    }
}

// ---------------------------------------------------------------------------
// The seam, and the loop
// ---------------------------------------------------------------------------

/// The seam every run welds: the joint, the travel, the setpoint and the one
/// disturbance kept from the scenario file.
struct Seam {
    /// The joint's two sheets, in µm.
    joint_um: (f64, f64),
    /// Travel speed, in mm/s (a scenario constant: the loop actuates power).
    speed_mm_s: f64,
    /// Operating point both the actuator and the setpoint come from, in W.
    base_power_w: f64,
    /// The setpoint, in µm: the depth the nominal operating point **produces**
    /// through this actuator's delivery offset. Not the joint's acceptance
    /// window — see the caveat.
    setpoint_um: f64,
    /// Amplitude of the spatter excursion the A-scans show, in µm.
    spatter_amp_um: f64,
    /// Frequency of that excursion, in Hz.
    spatter_freq_hz: f64,
    /// The in-tolerance band, in µm (`joint.alcu.oct_window_um`).
    tolerance_um: f64,
}

impl Seam {
    /// Load the seam: the joint and the scenario from the repository's own
    /// config, the setpoint from one query of the plant itself.
    fn load(config: &LoopConfig, sources: &Sources) -> Self {
        let root = repo_root();
        let scenario = Scenario::load(SCENARIO, root);
        let joint = Joint::load(&scenario.joint, root);
        // The scenario's spatter, and only that: the amplitude and the frequency
        // are read out of the file instead of being retyped here.
        let index = *pipeline::spatter_disturbances(&scenario)
            .first()
            .expect("the machine-error scenario schedules a spatter disturbance");
        let spatter = &scenario.disturbances[index];
        let spatter_amp_um = Scenario::amount_f64(spatter, "amp_um");
        let spatter_freq_hz = Scenario::amount_f64(spatter, "freq_hz");
        assert!(
            spatter_amp_um.is_finite() && spatter_amp_um >= 0.0,
            "the scenario's spatter amplitude must be finite and non-negative"
        );
        assert!(
            spatter_freq_hz.is_finite() && spatter_freq_hz > 0.0,
            "the scenario's spatter frequency must be finite and positive"
        );

        // The setpoint is the depth the nominal operating point produces, read
        // off the plant itself: the map starts a seam at the steady state of its
        // first input, so one call answers it.
        let actuator = Actuator::new(joint.nominal_power_w, sources);
        let mut probe = Plant::new(
            config,
            (joint.top_um, joint.bottom_um),
            actuator.delivered_w(),
            scenario.speed_mm_s,
            sources,
        );
        let _ = probe.advance_with_input(actuator.delivered_w(), scenario.speed_mm_s);
        let setpoint_um = probe.true_depth_um();
        assert!(
            setpoint_um.is_finite() && setpoint_um > 0.0,
            "the plant must answer the nominal operating point with a depth, got {setpoint_um}"
        );

        Seam {
            joint_um: (joint.top_um, joint.bottom_um),
            speed_mm_s: scenario.speed_mm_s,
            base_power_w: joint.nominal_power_w,
            setpoint_um,
            spatter_amp_um,
            spatter_freq_hz,
            tolerance_um: sources.value("joint.alcu.oct_window_um"),
        }
    }

    /// The depth excursion the A-scans show at `t_s`, in µm: the scenario's
    /// spatter tone, `amp · sin(2πft)`. It moves the **measurement** and never
    /// the weld, which is `docs/machine-error.md`'s separation.
    fn excursion_um(&self, t_s: f64) -> f64 {
        if self.spatter_amp_um <= 0.0 {
            return 0.0;
        }
        self.spatter_amp_um * (TAU * self.spatter_freq_hz * t_s).sin()
    }
}

/// One A-scan's journey through the station.
#[derive(Clone, Debug)]
struct Scan {
    /// Index of the A-scan in the seam.
    frame: usize,
    /// Time of the A-scan, in s from the start of the seam.
    t_s: f64,
    /// The plant's **true** keyhole depth, in µm.
    true_um: f64,
    /// The depth the A-scan *shows*, in µm: the true depth plus the spatter
    /// excursion.
    shown_um: f64,
    /// The depth the chain measured, in µm, **before** the calibration bias
    /// (`None` on a dark A-scan).
    measured_um: Option<f64>,
    /// The depth the station reported, in µm, **after** the calibration bias
    /// (`None` on a dark A-scan).
    reported_um: Option<f64>,
    /// The chain's verdict on this frame (`warmup`, `ok`, `spatter`, ...).
    class: String,
    /// The classifier's softmax probability of that class.
    confidence: f32,
    /// Linear amplitude of the profile's dominant peak (`|z|`).
    peak_amp: f64,
    /// The reflector was clamped to the imaged range: the depth saturated.
    clamped: bool,
    /// Power the laser was delivering, in W.
    delivered_w: f64,
}

/// One control window's outcome.
#[derive(Clone, Debug)]
struct Window {
    /// Index of the window in the seam.
    index: usize,
    /// The chain's verdict on the window's freshest frame.
    class: String,
    /// The classifier's confidence in that verdict.
    confidence: f32,
    /// §15's action for that frame's profile, in W and mm/s.
    action: ControlAction,
    /// The actuator clipped the law's request.
    clipped: bool,
    /// The command the laser accepted, in W.
    command_w: f64,
    /// Frames the realtime queue dropped in this window.
    drops: usize,
}

/// Everything one run produced.
struct Run {
    /// The row's label, as the tables print it.
    label: &'static str,
    /// The sensor model the run wrote its A-scans on.
    sensor: Sensor,
    /// The setpoint in bins the law was aiming at.
    target_bin: usize,
    /// This bench's full return at the setpoint, in `|z|`: the scale the dark
    /// rule and the peak-fraction KPI are taken of.
    full_return: f64,
    /// The dark rule's floor, in `|z|`: 1 % of `full_return`.
    dark_floor: f64,
    /// One record per A-scan.
    scans: Vec<Scan>,
    /// One record per control window.
    windows: Vec<Window>,
    /// The plant's true depth when the seam ended, in µm.
    end_true_um: f64,
    /// The power the laser was delivering when the seam ended, in W.
    end_delivered_w: f64,
}

impl Run {
    /// A-scans the station found no usable depth on.
    fn dark(&self) -> usize {
        self.scans
            .iter()
            .filter(|s| s.reported_um.is_none())
            .count()
    }

    /// Fraction of the A-scans the station found no usable depth on.
    fn dark_frac(&self) -> f64 {
        self.dark() as f64 / self.scans.len() as f64
    }

    /// A-scans carrying a wrong depth: further than [`WRONG_BINS`] bins from the
    /// depth the A-scan was written at.
    fn wrong(&self) -> usize {
        let dz = self.sensor.depth_bin_um;
        self.scans
            .iter()
            .filter(|s| {
                s.reported_um
                    .is_some_and(|r| (r - s.shown_um).abs() > WRONG_BINS * dz)
            })
            .count()
    }

    /// Fraction of the A-scans carrying a wrong depth.
    fn wrong_frac(&self) -> f64 {
        self.wrong() as f64 / self.scans.len() as f64
    }

    /// Fraction of the A-scans whose reflector was clamped to the imaged range:
    /// a saturated depth, which is the one way a depth bin can lose a depth.
    fn clamped_frac(&self) -> f64 {
        self.scans.iter().filter(|s| s.clamped).count() as f64 / self.scans.len() as f64
    }

    /// The sensor's own depth error: mean `reported − shown` over the A-scans
    /// that measured, in µm. This is what the error did to the depth it was
    /// given, before the loop had a chance to answer.
    fn shift_um(&self) -> f64 {
        mean(self.errors().into_iter())
    }

    /// `reported − shown` of every A-scan that measured, in µm.
    fn errors(&self) -> Vec<f64> {
        self.scans
            .iter()
            .filter_map(|s| Some(s.reported_um? - s.shown_um))
            .collect()
    }

    /// The spread of that error, in µm: one standard deviation over the A-scans
    /// that measured. **A model output, not measurement uncertainty.**
    fn scatter_um(&self) -> f64 {
        let errs = self.errors();
        if errs.len() < 2 {
            return 0.0;
        }
        let m = mean(errs.iter().copied());
        (errs.iter().map(|e| (e - m) * (e - m)).sum::<f64>() / (errs.len() - 1) as f64).sqrt()
    }

    /// Worst `|reported − shown|` over the seam, in µm.
    fn worst_um(&self) -> f64 {
        self.errors()
            .into_iter()
            .map(f64::abs)
            .fold(0.0_f64, f64::max)
    }

    /// Mean reported depth over the A-scans that measured, in µm.
    fn mean_reported_um(&self) -> f64 {
        mean(self.scans.iter().filter_map(|s| s.reported_um))
    }

    /// Mean depth the chain measured **before** the calibration bias, in µm.
    fn mean_measured_um(&self) -> f64 {
        mean(self.scans.iter().filter_map(|s| s.measured_um))
    }

    /// Mean `|reported − shown|` over the A-scans that measured, in µm.
    fn mean_abs_err_um(&self) -> f64 {
        mean(self.errors().into_iter().map(f64::abs))
    }

    /// Fraction of the A-scans reported inside `tolerance_um` of the setpoint.
    /// A dark A-scan counts as outside: a station that cannot measure has not
    /// held the tolerance.
    fn in_tolerance_frac(&self, tolerance_um: f64, setpoint_um: f64) -> f64 {
        if self.scans.is_empty() {
            return 0.0;
        }
        let inside = self
            .scans
            .iter()
            .filter(|s| {
                s.reported_um
                    .is_some_and(|r| (r - setpoint_um).abs() <= tolerance_um)
            })
            .count();
        inside as f64 / self.scans.len() as f64
    }

    /// Fraction of the control windows the actuator clipped the law's request in.
    fn clipped_frac(&self) -> f64 {
        if self.windows.is_empty() {
            return 0.0;
        }
        self.windows.iter().filter(|w| w.clipped).count() as f64 / self.windows.len() as f64
    }

    /// Fraction of the control windows whose command sat at the actuator's band
    /// edge: the law asked for more than the band has.
    fn band_edge_frac(&self, band: (f64, f64)) -> f64 {
        if self.windows.is_empty() {
            return 0.0;
        }
        let at_edge = self
            .windows
            .iter()
            .filter(|w| {
                (w.command_w - band.0).abs() <= BAND_EDGE_W
                    || (w.command_w - band.1).abs() <= BAND_EDGE_W
            })
            .count();
        at_edge as f64 / self.windows.len() as f64
    }

    /// Mean classifier confidence over the windows the chain gave a verdict to.
    fn mean_confidence(&self) -> f64 {
        mean(
            self.windows
                .iter()
                .filter(|w| w.class != WARMUP)
                .map(|w| f64::from(w.confidence)),
        )
    }

    /// Mean peak amplitude as a fraction of this bench's full return: how much
    /// of the return the error left in the peak.
    fn mean_peak_frac(&self) -> f64 {
        if self.full_return <= 0.0 {
            return 0.0;
        }
        mean(self.scans.iter().map(|s| s.peak_amp)) / self.full_return
    }

    /// Class histogram of the windows, as `(class, count)`, in `chain::CLASSES`
    /// order and then anything else.
    fn class_counts(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = CLASSES
            .iter()
            .map(|c| {
                (
                    c.to_string(),
                    self.windows.iter().filter(|w| w.class == *c).count(),
                )
            })
            .collect();
        let warmup = self.windows.iter().filter(|w| w.class == WARMUP).count();
        if warmup > 0 {
            out.push((WARMUP.to_string(), warmup));
        }
        out
    }

    /// The span the command covered, in W: `(min, max)`.
    fn command_span_w(&self) -> (f64, f64) {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for w in &self.windows {
            lo = lo.min(w.command_w);
            hi = hi.max(w.command_w);
        }
        if lo > hi {
            (0.0, 0.0)
        } else {
            (lo, hi)
        }
    }
}

/// Mean of a finite iterator, 0.0 when it is empty (an empty mean is not a
/// number, and no KPI here may print one).
fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut n) = (0.0_f64, 0usize);
    for v in values {
        sum += v;
        n += 1;
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

/// Everything a run needs besides the sensor model.
struct Plan {
    /// The loop's own config: mesh, time base, API cost, queue.
    config: LoopConfig,
    /// The seam every run welds.
    seam: Seam,
    /// The ledger, read once (a `&'static` handle: it is compiled in).
    sources: &'static Sources,
    /// The actuator's band, in W, so every KPI asks the same laser.
    band: (f64, f64),
}

impl Plan {
    /// Load the loop, the seam and the laser's band.
    fn load() -> Self {
        let sources = Sources::load();
        let config = LoopConfig::new(reference_recipe());
        let seam = Seam::load(&config, &sources);
        let band = Actuator::new(seam.base_power_w, &sources).band_w();
        Self {
            config,
            seam,
            sources,
            band,
        }
    }

    /// The in-tolerance KPI of a run, against this seam's band and setpoint.
    fn in_tolerance(&self, run: &Run) -> f64 {
        run.in_tolerance_frac(self.seam.tolerance_um, self.seam.setpoint_um)
    }
}

/// Run the seam once, on the sensor model `sensor`, and report what arrived at
/// the other end.
///
/// Per control window ([`WINDOW`] A-scans): the laser answers the last request
/// with one **exact** step of its first-order lag over the whole window (the
/// command is constant inside a window, so one exponential step *is* the ODE's
/// solution and not an approximation of it); the window's A-scans are written
/// from the plant's state at the power the laser is delivering;
/// [`run_pipeline`] measures them; the window's freshest profile becomes one
/// action; the action reaches the laser before the next window's first A-scan.
///
/// The **calibration bias is applied to the reported number and to nothing
/// upstream of it** — `sim::MachineError`'s own separation — and the law acts on
/// the *reported* depth, because that is what a station's loop reads.
fn run_seam(label: &'static str, sensor: Sensor, plan: &Plan) -> Run {
    sensor.validate();
    let config = &plan.config;
    let seam = &plan.seam;
    let mesh = &config.mesh;
    let n = mesh.n;
    let dz = sensor.depth_bin_um;
    let window_frames = config.window_frames();
    assert_eq!(
        window_frames, WINDOW,
        "the loop's window is the chain's feature window"
    );
    let dt = config.dt_s();
    let window_s = config.window_s();

    // The setpoint in the run's own bins, and the dark rule's scale: this
    // bench's own full return at the setpoint, with the k-grid aligned and the
    // noise off, so the rule measures the bench and not the error.
    let target_bin = ((seam.setpoint_um / dz).round() as usize).min(sensor.range_bins(n) as usize);
    let mut probe = VirtualOct::new(n, sensor.aligned_and_noise_free(), NOISE_SEED);
    // A bin too fine to image the setpoint clamps this probe too (the 4 um row
    // of the printout): the full return is the bench's *amplitude* scale, which
    // depends on the bin width and not on the depth, so the dark rule keeps its
    // meaning on that row as well.
    let (ideal, _) = probe.ascan(seam.setpoint_um);
    let full_return =
        run_pipeline(mesh, &[ideal], target_bin, config.rate_hz(), 0.0, 1).steps[0].peak_amp;
    assert!(
        full_return > 0.0,
        "the bench must return a peak at the setpoint"
    );
    let dark_floor = MIN_MEASURABLE_FRACTION * full_return;

    // The station: the plant at the nominal operating point, the laser holding
    // it, and the virtual OCT on this sensor model.
    let mut actuator = Actuator::new(seam.base_power_w, &plan.sources);
    let mut plant = Plant::new(
        config,
        seam.joint_um,
        actuator.delivered_w(),
        seam.speed_mm_s,
        &plan.sources,
    );
    let mut oct = VirtualOct::new(n, sensor, NOISE_SEED);

    let mut scans: Vec<Scan> = Vec::with_capacity(WINDOWS * window_frames);
    let mut windows: Vec<Window> = Vec::with_capacity(WINDOWS);
    let mut t_s = 0.0_f64;

    for index in 0..WINDOWS {
        // 1. The laser answers the last request over the whole window.
        let delivered_w = actuator.step(window_s);
        // 2. The window's A-scans, written from the plant's state.
        let mut frames: Vec<Vec<f64>> = Vec::with_capacity(window_frames);
        for frame in 0..window_frames {
            let _ = plant.advance_with_input(delivered_w, seam.speed_mm_s);
            let true_um = plant.true_depth_um();
            let shown_um = true_um + seam.excursion_um(t_s);
            let (scan, clamped) = oct.ascan(shown_um);
            frames.push(scan);
            scans.push(Scan {
                frame: index * window_frames + frame,
                t_s,
                true_um,
                shown_um,
                measured_um: None,
                reported_um: None,
                class: WARMUP.to_string(),
                confidence: 0.0,
                peak_amp: 0.0,
                clamped,
                delivered_w,
            });
            t_s += dt;
        }
        // 3. The chain measures the window.
        let report = run_pipeline(
            mesh,
            &frames,
            target_bin,
            config.rate_hz(),
            config.api_latency_us,
            config.queue_cap,
        );
        assert_eq!(
            report.steps.len(),
            window_frames,
            "the chain answers every A-scan of a window"
        );
        let base = index * window_frames;
        for (offset, step) in report.steps.iter().enumerate() {
            let scan = &mut scans[base + offset];
            scan.class = step.class.clone();
            scan.confidence = step.confidence;
            scan.peak_amp = step.peak_amp;
            // The dark rule, then the calibration bias, in the order a real
            // station applies them: a peak below the floor is no depth, and a
            // depth that exists is reported through the calibration.
            if step.peak_amp >= dark_floor {
                let measured = step.peak_bin as f64 * dz;
                scan.measured_um = Some(measured);
                scan.reported_um = Some((measured + sensor.calibration_bias_um).max(0.0));
            }
        }
        // 4. The freshest profile of the window becomes one action. A peak at
        //    the detector floor is *no* peak, so the law holds the operating
        //    point instead of correcting towards noise.
        let last = report.steps.last().expect("a window has A-scans");
        let freshest = &scans[base + window_frames - 1];
        let reported_bin = freshest
            .reported_um
            .map_or(0, |r| (r / dz).round() as usize);
        let profile = DepthProfile {
            bins: Vec::new(),
            peak_bin: reported_bin,
            peak_amp: if last.peak_amp >= dark_floor {
                last.peak_amp
            } else {
                0.0
            },
        };
        let action = control::step(&profile, target_bin, actuator.command_w(), seam.speed_mm_s);
        // 5. The action reaches the laser before the next window's first
        //    A-scan. The loop actuates power, not travel: the speed the law
        //    returns is the scenario's constant and is reported, not applied.
        actuator.request(action.laser_power_w);
        windows.push(Window {
            index,
            class: last.class.clone(),
            confidence: last.confidence,
            action,
            clipped: actuator.saturated(),
            command_w: actuator.command_w(),
            drops: report.drops,
        });
    }

    Run {
        label,
        sensor,
        target_bin,
        full_return,
        dark_floor,
        scans,
        windows,
        end_true_um: plant.true_depth_um(),
        end_delivered_w: actuator.delivered_w(),
    }
}

/// `(class changes, action changes)` against the nominal run, window by window:
/// the two things a station acts on.
fn changes(run: &Run, nominal: &Run) -> (usize, usize) {
    let class = run
        .windows
        .iter()
        .zip(&nominal.windows)
        .filter(|(a, b)| a.class != b.class)
        .count();
    let action = run
        .windows
        .iter()
        .zip(&nominal.windows)
        .filter(|(a, b)| {
            (a.action.laser_power_w - b.action.laser_power_w).abs() > 1e-9
                || a.action.defect != b.action.defect
        })
        .count();
    (class, action)
}

// ---------------------------------------------------------------------------
// The sweep: five axes plus two stacks, and the rows the tables print
// ---------------------------------------------------------------------------

/// One level of one axis: a label and the sensor model it runs on.
struct Level {
    /// The level's label, as the tables print it.
    label: &'static str,
    /// The sensor model this level runs on.
    sensor: Sensor,
}

/// One axis of the sweep: what is varied, and the levels it is varied over.
struct Axis {
    /// The axis's name, as the tables print it.
    name: &'static str,
    /// What the knob stands for, and what it does not.
    what: &'static str,
    /// The levels, nominal included, in the order they print.
    levels: Vec<Level>,
}

impl Axis {
    /// The five axes of the sweep plus the two stacked rows. Every level is a
    /// labelled model choice of this file; the nominal level is the sensor every
    /// other page runs on.
    fn all() -> Vec<Axis> {
        let nominal = Sensor::nominal();
        let k = |eps: f64| nominal.with_dk_scale_frac(eps);
        let skew = |nu: f64| nominal.with_k_skew_frac(nu);
        let noise = |rel: f64| nominal.with_noise_rel(rel);
        let bias = |um: f64| nominal.with_calibration_bias_um(um);
        let bin = |um: f64| nominal.with_depth_bin_um(um);
        vec![
            Axis {
                name: "k-grid misalignment",
                what: "the spectrometer's dk against the dk the processing assumes: a depth \
                       scale error, so the shift grows with the depth",
                levels: vec![
                    Level {
                        label: "  -2.0 %",
                        sensor: k(-0.02),
                    },
                    Level {
                        label: "  -1.0 %",
                        sensor: k(-0.01),
                    },
                    Level {
                        label: "   0.0 % (nominal)",
                        sensor: k(0.0),
                    },
                    Level {
                        label: "  +1.0 %",
                        sensor: k(0.01),
                    },
                    Level {
                        label: "  +2.0 %",
                        sensor: k(0.02),
                    },
                ],
            },
            Axis {
                name: "k-grid nonlinearity",
                what: "the chirp a k-linearisation leaves behind: it spends the keyhole's \
                       peak over +-nu*z bins and moves the depth hardly at all",
                levels: vec![
                    Level {
                        label: "   0 % (nominal)",
                        sensor: skew(0.0),
                    },
                    Level {
                        label: "   1 %",
                        sensor: skew(0.01),
                    },
                    Level {
                        label: "   2 %",
                        sensor: skew(0.02),
                    },
                    Level {
                        label: "   5 %",
                        sensor: skew(0.05),
                    },
                    Level {
                        label: "  10 %",
                        sensor: skew(0.10),
                    },
                ],
            },
            Axis {
                name: "noise",
                what: "Gaussian sample noise on the interferogram, as a fraction of the \
                       keyhole's amplitude: a precision term at the low levels, a false depth \
                       at the high ones",
                levels: vec![
                    Level {
                        label: "  0.1 %",
                        sensor: noise(0.001),
                    },
                    Level {
                        label: "  1 % (nominal)",
                        sensor: noise(0.01),
                    },
                    Level {
                        label: " 10 %",
                        sensor: noise(0.10),
                    },
                    Level {
                        label: " 50 %",
                        sensor: noise(0.50),
                    },
                    Level {
                        label: "200 %",
                        sensor: noise(2.00),
                    },
                ],
            },
            Axis {
                name: "calibration bias",
                what: "a constant added to the reported number and to nothing else \
                       (sim::MachineError's definition); the law acts on the report, so the \
                       loop answers a bias it cannot see",
                levels: vec![
                    Level {
                        label: "-320 um",
                        sensor: bias(-320.0),
                    },
                    Level {
                        label: "-160 um",
                        sensor: bias(-160.0),
                    },
                    Level {
                        label: " -80 um",
                        sensor: bias(-80.0),
                    },
                    Level {
                        label: "   0 um (nominal)",
                        sensor: bias(0.0),
                    },
                    Level {
                        label: " +80 um",
                        sensor: bias(80.0),
                    },
                    Level {
                        label: "+160 um",
                        sensor: bias(160.0),
                    },
                    Level {
                        label: "+320 um",
                        sensor: bias(320.0),
                    },
                ],
            },
            Axis {
                name: "depth-bin quantisation",
                what: "the sensor's own resolution, not an error: the k-grid is derived from \
                       it, so a finer bin is a narrower imaged range",
                levels: vec![
                    Level {
                        label: "  4 um",
                        sensor: bin(4.0),
                    },
                    Level {
                        label: "  8 um (nominal)",
                        sensor: bin(8.0),
                    },
                    Level {
                        label: " 16 um",
                        sensor: bin(16.0),
                    },
                    Level {
                        label: " 32 um",
                        sensor: bin(32.0),
                    },
                ],
            },
            Axis {
                name: "stacked",
                what: "all four errors at once, which is the question a station actually asks: \
                       the plausible stack is +1 % k-step, 2 % nonlinearity, 10 % noise and \
                       +80 um bias on the 8 um bin; the worst stack is +2 %, 10 %, 200 % and \
                       +320 um on the 4 um bin",
                levels: vec![
                    Level {
                        label: "plausible",
                        sensor: nominal
                            .with_dk_scale_frac(0.01)
                            .with_k_skew_frac(0.02)
                            .with_noise_rel(0.10)
                            .with_calibration_bias_um(80.0),
                    },
                    Level {
                        label: "worst",
                        sensor: nominal
                            .with_dk_scale_frac(0.02)
                            .with_k_skew_frac(0.10)
                            .with_noise_rel(2.00)
                            .with_calibration_bias_um(320.0)
                            .with_depth_bin_um(4.0),
                    },
                ],
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// The printout
// ---------------------------------------------------------------------------

fn main() {
    let started = Instant::now();
    let plan = Plan::load();
    let axes = Axis::all();

    // ---- 1. the nominal run, and its replay --------------------------------
    let t_runs = Instant::now();
    let nominal = run_seam("nominal", Sensor::nominal(), &plan);
    let replay = run_seam("replay", Sensor::nominal(), &plan);

    // ---- 2. the sweep ------------------------------------------------------
    let runs: Vec<(&Axis, Vec<Run>)> = axes
        .iter()
        .map(|axis| {
            let levels: Vec<Run> = axis
                .levels
                .iter()
                .map(|level| run_seam(level.label, level.sensor, &plan))
                .collect();
            (axis, levels)
        })
        .collect();
    let runs_s = t_runs.elapsed().as_secs_f64();

    print_header(&plan, &nominal);
    print_axes(&axes);
    print_trace(&nominal);
    for (i, (axis, levels)) in runs.iter().enumerate() {
        print_axis(i + 1, axis, levels, &nominal, &plan);
    }
    print_ranking(&runs, &nominal, &plan);
    print_checks(&runs, &nominal, &replay);
    print_cost(started, runs_s, &runs);

    println!("{DISCLAIMER}");
}

/// The banner: what this is, the loop's constants, the seam, the sensor's
/// derived k-grid, and the disclaimer that keeps it from being read as a
/// measurement.
fn print_header(plan: &Plan, nominal: &Run) {
    let seam = &plan.seam;
    let sensor = Sensor::nominal();
    let n = plan.config.mesh.n;
    let band = sensor.band_nm(n);
    let laser = Actuator::new(seam.base_power_w, &plan.sources);
    println!(
        "WeldScope virtual OCT error propagation — four sensor errors through the station loop"
    );
    println!("{DISCLAIMER}");
    println!();
    println!(
        "  the seam      {SCENARIO}: {} um stack, {} mm/s, {} W nominal",
        seam.joint_um.0 + seam.joint_um.1,
        seam.speed_mm_s,
        seam.base_power_w
    );
    println!(
        "  the setpoint  {:.1} um = the depth the nominal operating point produces \
        ({:.0} W delivered), i.e. bin {} of the nominal axis",
        seam.setpoint_um,
        laser.delivered_w(),
        nominal.target_bin
    );
    println!(
        "  the stimulus  spatter {:.0} um at {:.0} Hz — the scenario's own, and the only \
        disturbance kept",
        seam.spatter_amp_um, seam.spatter_freq_hz
    );
    println!(
        "  the loop      {WINDOWS} control windows x {WINDOW} A-scans = {} A-scans = \
        {:.2} ms of seam at {} kHz",
        WINDOWS * WINDOW,
        WINDOWS as f64 * plan.config.window_s() * 1.0e3,
        plan.config.rate_hz() / 1.0e3
    );
    println!(
        "  the law       fpgasim::control's P law: {GAIN_PER_BIN:.3} per bin, clamped to \
        {MAX_ADJUST:.2}; the laser: {:.0} ms lag, {}-{:.0} W band, {:.0} W step",
        laser.tau_s() * 1.0e3,
        plan.band.0,
        plan.band.1,
        laser.step_limit_w()
    );
    println!(
        "  the sensor    n = {LOOP_MESH_N} k-samples, dz = {:.0} um -> dk = {:.4} rad/um, \
        band {:.0}-{:.0} nm at {CENTRE_WAVELENGTH_NM:.0} nm, imaged range {:.0} um, \
        group index {GROUP_INDEX:.1}",
        sensor.depth_bin_um,
        sensor.dk_per_um(n),
        band.0,
        band.1,
        sensor.range_um(n)
    );
    println!(
        "  the dark rule a peak below {:.3} = {:.0} % of this bench's full return ({:.2} at \
        the setpoint) is no depth",
        nominal.dark_floor,
        MIN_MEASURABLE_FRACTION * 100.0,
        nominal.full_return
    );
    println!(
        "  the wrong rule a reported depth further than {WRONG_BINS:.1} bins = {:.0} um from \
        the depth the A-scan was written at is a wrong depth",
        WRONG_BINS * sensor.depth_bin_um
    );
    println!();
}

/// The axes and their levels, with what each knob stands for.
fn print_axes(axes: &[Axis]) {
    println!("1. The four errors this example propagates, and the two stacks");
    println!();
    for (i, axis) in axes.iter().enumerate() {
        let levels: Vec<&str> = axis.levels.iter().map(|l| l.label.trim()).collect();
        println!("  {}. {}", i + 1, axis.name);
        println!("     what: {}", axis.what);
        println!("     levels: {}", levels.join(" | "));
    }
    println!();
}

/// The nominal seam, window by window: what the loop actually did when the
/// sensor was right, which is what every other row is a change from.
fn print_trace(nominal: &Run) {
    println!("1b. The nominal seam, window by window (every {TRACE_STRIDE}th of the {WINDOWS})");
    println!();
    println!(
        "     {:>5} {:>6} {:>9} {:>9} {:>9} {:>9} {:>11} {:>5} {:>8} {:>9}",
        "win",
        "frame",
        "t us",
        "true um",
        "shown um",
        "report um",
        "class",
        "conf",
        "deliv. W",
        "cmd W"
    );
    for w in (0..nominal.windows.len()).step_by(TRACE_STRIDE) {
        let window = &nominal.windows[w];
        let scan = &nominal.scans[(w + 1) * WINDOW - 1];
        println!(
            "     {:>5} {:>6} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>11} {:>5.2} {:>8.1} \
            {:>9.1}",
            window.index,
            scan.frame,
            scan.t_s * 1.0e6,
            scan.true_um,
            scan.shown_um,
            scan.reported_um.unwrap_or(0.0),
            window.class,
            f64::from(window.confidence),
            scan.delivered_w,
            window.command_w
        );
    }
    println!();
    println!(
        "     the class column is pinned at `incomplete` on this seam, and that is a \
        property of the chain rather than of the sensor: `chain::PENE_THRESH` is 250 bins of the \
        legacy 5 um scale (1.25 mm) while this keyhole sits at bin {} of the loop's 8 um axis, \
        so the window's penetration ratio is 0 on every row and the verdict rests on the mean \
        and the scatter alone. A scale mismatch between the chain's bin-domain thresholds and \
        the loop's depth axis, printed rather than tuned away.",
        nominal.target_bin
    );
    println!();
}

/// One axis's result tables: every level next to the nominal run, with the
/// change each KPI underwent, and the reading the numbers support.
fn print_axis(number: usize, axis: &Axis, levels: &[Run], nominal: &Run, plan: &Plan) {
    println!("2.{number}  {} — {}", axis.name, axis.what);
    println!();
    println!(
        "     {:<20} {:>9} {:>9} {:>9} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>5} {:>7}",
        "level",
        "shift um",
        "scatter",
        "wrong",
        "class",
        "action",
        "clip",
        "band",
        "dark",
        "clamp",
        "conf",
        "in-tol"
    );
    println!(
        "     {:<20} {:>9} {:>9} {:>9} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>5} {:>7}",
        "", "", "um", "frac", "chg", "chg", "frac", "frac", "frac", "frac", "", "frac"
    );
    for run in levels {
        let (class, action) = changes(run, nominal);
        println!(
            "     {:<20} {:>9.1} {:>9.1} {:>9.3} {:>7} {:>7} {:>7.3} {:>7.3} {:>7.3} \
            {:>7.3} {:>5.2} {:>7.3}",
            run.label.trim(),
            run.shift_um(),
            run.scatter_um(),
            run.wrong_frac(),
            class,
            action,
            run.clipped_frac(),
            run.band_edge_frac(plan.band),
            run.dark_frac(),
            run.clamped_frac(),
            run.mean_confidence(),
            plan.in_tolerance(run)
        );
    }
    println!();
    println!(
        "     {:<20} {:>9} {:>9} {:>9} {:>9} {:>13} {:>6} {:>8} {:<26}",
        "level",
        "true end",
        "reported",
        "stn err",
        "mean|err|",
        "command span",
        "peak",
        "deliv. W",
        "classes of the windows"
    );
    println!(
        "     {:<20} {:>9} {:>9} {:>9} {:>9} {:>13} {:>6} {:>8} {:<26}",
        "", "um", "mean um", "um", "um", "W", "frac", "end", ""
    );
    for run in levels {
        let classes: Vec<String> = run
            .class_counts()
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(class, count)| format!("{class}:{count}"))
            .collect();
        println!(
            "     {:<20} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>13} {:>6.2} {:>8.1} {:<26}",
            run.label.trim(),
            run.end_true_um,
            run.mean_reported_um(),
            run.mean_reported_um() - mean(run.scans.iter().map(|s| s.true_um)),
            run.mean_abs_err_um(),
            format!(
                "{:.1}-{:.1}",
                run.command_span_w().0,
                run.command_span_w().1
            ),
            run.mean_peak_frac(),
            run.end_delivered_w,
            classes.join(" ")
        );
    }
    println!();
    println!("     reading: {}", reading(axis, levels, nominal, plan));
    println!();
}

/// The run of one level, by its label.
fn level<'a>(levels: &'a [Run], label: &str) -> &'a Run {
    levels
        .iter()
        .find(|r| r.label.trim() == label)
        .unwrap_or_else(|| panic!("no level labelled {label:?} in this axis"))
}

/// What one axis's numbers say, in one sentence each, computed from the runs
/// they describe — so the prose cannot drift away from the table above it.
fn reading(axis: &Axis, levels: &[Run], nominal: &Run, plan: &Plan) -> String {
    let dz = nominal.sensor.depth_bin_um;
    let band = plan.band;
    let actions = |run: &Run| changes(run, nominal).1;
    match axis.name {
        "k-grid misalignment" => {
            let lo = level(levels, "-2.0 %");
            let hi = level(levels, "+2.0 %");
            format!(
                "a -2 % k-step error is {:.1} um ({:.1} bins) and a +2 % one {:+.1} um \
                ({:.1} bins) at this depth — the shift is the depth times the error, so it grows \
                with the keyhole — and the loop answers it in {} of {WINDOWS} windows, \
                which moves the true depth by {:+.1} and {:+.1} um",
                lo.shift_um(),
                lo.shift_um() / dz,
                hi.shift_um(),
                hi.shift_um() / dz,
                actions(hi),
                lo.end_true_um - nominal.end_true_um,
                hi.end_true_um - nominal.end_true_um
            )
        }
        "k-grid nonlinearity" => {
            let mid = level(levels, "5 %");
            let top = level(levels, "10 %");
            format!(
                "up to 5 % nothing but the return moves: the depth stays at {:+.1} um, no \
                class and no action changes, and the peak falls from {:.2} to {:.2} of the full \
                return — the peak fraction is the one KPI that sees this error at all; at 10 % the \
                surface return at bin 0 — which a zero-depth reflector keeps, having no frequency \
                to chirp — takes the peak, \
                {:.0} % of the A-scans report a wrong depth, {:.0} % of the windows clip the \
                law's request and {:.0} % sit at the band's edge, and nothing goes dark: \
                {:.0} % dark, {:.2} mean confidence",
                mid.shift_um(),
                nominal.mean_peak_frac(),
                mid.mean_peak_frac(),
                100.0 * top.wrong_frac(),
                100.0 * top.clipped_frac(),
                100.0 * top.band_edge_frac(band),
                100.0 * top.dark_frac(),
                top.mean_confidence()
            )
        }
        "noise" => {
            let mid = level(levels, "50 %");
            let top = level(levels, "200 %");
            format!(
                "up to 50 % noise nothing moves: the depth stays at {:+.1} um and the scatter \
                at {:.1} um against the nominal {:.1} um, because a depth is a whole bin and a \
                perturbation smaller than the gap between two bins cannot move it — noise is \
                invisible to this station until it competes with the peak; at 200 % — the noise is \
                twice the keyhole's amplitude — one A-scan in {:.0} reports a wrong depth, the \
                class changes on {} of {WINDOWS} windows and {:.0} % of the windows clip",
                mid.shift_um(),
                mid.scatter_um(),
                nominal.scatter_um(),
                1.0 / top.wrong_frac().max(1e-9),
                changes(top, nominal).0,
                100.0 * top.clipped_frac()
            )
        }
        "calibration bias" => {
            let lo = level(levels, "-320 um");
            let hi = level(levels, "+320 um");
            format!(
                "the report moves by exactly the bias ({:+.1} and {:+.1} um) while the \
                chain's own measurement does not move at all, and because the law acts on the \
                report the loop drives the true depth {:+.1} and {:+.1} um away from where it was \
                and sits at the band's edge on {:.0} and {:.0} % of the windows: the loop is \
                answering an error it cannot see",
                lo.shift_um(),
                hi.shift_um(),
                lo.end_true_um - nominal.end_true_um,
                hi.end_true_um - nominal.end_true_um,
                100.0 * lo.band_edge_frac(band),
                100.0 * hi.band_edge_frac(band)
            )
        }
        "depth-bin quantisation" => {
            let fine = level(levels, "4 um");
            let coarse = level(levels, "32 um");
            format!("16 and 32 um quantise the report to half a bin ({:.1} and {:.1} um of \
                scatter) without moving the mean ({:+.1} and {:+.1} um), and they quieten the \
                loop: the command span shrinks from {:.1}-{:.1} W to {:.1}-{:.1} W because the \
                coarser bin smooths the spatter the law reacts to; 4 um cannot image a {:.0} um \
                keyhole in a {:.0} um range, so every A-scan clamps, the setpoint clamps with it, \
                the law sees no error at all and holds {:.1} W while the report is {:.0} um wrong — \
                the one saturation that hides from the controller",
                level(levels, "16 um").scatter_um(), coarse.scatter_um(),
                level(levels, "16 um").shift_um(), coarse.shift_um(),
                nominal.command_span_w().0, nominal.command_span_w().1,
                coarse.command_span_w().0, coarse.command_span_w().1, nominal.mean_reported_um(),
                fine.sensor.range_um(LOOP_MESH_N), fine.command_span_w().1,
                fine.mean_reported_um() - mean(fine.scans.iter().map(|s| s.true_um)))
        }
        _ => {
            let plausible = level(levels, "plausible");
            let worst = level(levels, "worst");
            format!(
                "the plausible stack is its bias ({:+.1} um of the {:+.1} um shift, {} of {} \
                actions changed) with the other three errors lost inside it; the worst stack's \
                clamp ({:.0} % of the A-scans) hands the controller a depth it trusts, so the \
                errors do not add — they hide",
                plausible.sensor.calibration_bias_um,
                plausible.shift_um(),
                actions(plausible),
                WINDOWS,
                100.0 * worst.clamped_frac()
            )
        }
    }
}

/// A KPI of one run. `nominal` is the same seam on the nominal sensor, so the
/// two change-count KPIs can count against it; every other KPI ignores it.
type KpiFn = fn(&Run, &Run, &Plan) -> f64;

/// The KPIs the ranking orders the errors by: what a station is judged on.
const KPIS: [(&str, KpiFn); 10] = [
    ("depth shift [um]", |r, n, p| {
        let _ = (n, p);
        r.shift_um()
    }),
    ("depth scatter [um]", |r, n, p| {
        let _ = (n, p);
        r.scatter_um()
    }),
    ("wrong-depth fraction", |r, n, p| {
        let _ = (n, p);
        r.wrong_frac()
    }),
    ("class changes [windows]", |r, n, p| {
        let _ = p;
        changes(r, n).0 as f64
    }),
    ("action changes [windows]", |r, n, p| {
        let _ = p;
        changes(r, n).1 as f64
    }),
    ("band-edge saturation", |r, n, p| {
        let _ = n;
        r.band_edge_frac(p.band)
    }),
    ("clipped requests", |r, n, p| {
        let _ = (n, p);
        r.clipped_frac()
    }),
    ("mean confidence", |r, n, p| {
        let _ = (n, p);
        r.mean_confidence()
    }),
    ("in-tolerance fraction", |r, n, p| {
        let _ = n;
        p.in_tolerance(r)
    }),
    ("peak fraction", |r, n, p| {
        let _ = (n, p);
        r.mean_peak_frac()
    }),
];

/// Which error moves which KPI most: the ranking the whole sweep exists for.
fn print_ranking(runs: &[(&Axis, Vec<Run>)], nominal: &Run, plan: &Plan) {
    println!("3. Which error moves which KPI most — the largest change from the nominal run");
    println!();
    println!(
        "     {:<26} {:>12} {:<28} {:>26}",
        "KPI", "largest", "axis / level", "nominal -> level"
    );
    for (name, kpi) in KPIS {
        let nominal_value = kpi(nominal, nominal, plan);
        let mut best: Option<(f64, &str, &str, f64)> = None;
        let mut tied = 0usize;
        for (axis, levels) in runs {
            for run in levels {
                if run.label.trim().ends_with("(nominal)") {
                    continue;
                }
                let value = kpi(run, nominal, plan);
                let delta = value - nominal_value;
                match best {
                    Some((b, _, _, _)) if (delta.abs() - b.abs()).abs() <= 1e-9 => tied += 1,
                    Some((b, _, _, _)) if delta.abs() < b.abs() => {}
                    _ => {
                        best = Some((delta, axis.name, run.label.trim(), value));
                        tied = 0;
                    }
                }
            }
        }
        let (delta, axis, level, value) = best.expect("the sweep has non-nominal levels");
        let tie = if tied > 0 {
            format!(" (tied with {tied} more)")
        } else {
            String::new()
        };
        println!(
            "     {:<26} {:>+12.3} {:<28} {:>26}",
            name,
            delta,
            format!("{axis} / {level}{tie}"),
            format!("{} -> {}", fmt_kpi(nominal_value), fmt_kpi(value))
        );
    }
    println!();
}

/// A KPI value as the ranking prints it.
fn fmt_kpi(value: f64) -> String {
    format!("{value:.3}")
}

/// The checks: relations on the runs just produced, asserted before anything
/// above can be read as a result.
fn print_checks(runs: &[(&Axis, Vec<Run>)], nominal: &Run, replay: &Run) {
    let dz = nominal.sensor.depth_bin_um;
    let levels_of = |name: &str| -> Vec<&Run> {
        runs.iter()
            .filter(|(axis, _)| axis.name == name)
            .flat_map(|(_, levels)| levels.iter())
            .filter(|r| !r.label.trim().ends_with("(nominal)"))
            .collect()
    };
    let mut failures: Vec<String> = Vec::new();
    let mut check = |what: &str, ok: bool, detail: String| {
        if ok {
            println!("     ok   {what} ({detail})");
        } else {
            failures.push(format!("{what} ({detail})"));
        }
    };

    println!("4. The checks this run asserts on its own output");
    println!();
    check(
        "the chain reads the depth it was written",
        nominal.worst_um() <= 2.0 * dz,
        format!(
            "worst {:.1} um = {:.2} bins over {} A-scans",
            nominal.worst_um(),
            nominal.worst_um() / dz,
            nominal.scans.len()
        ),
    );
    check(
        "the nominal sensor neither darkens nor misplaces a depth",
        nominal.dark() == 0 && nominal.wrong() == 0,
        format!(
            "{} dark, {} wrong of {}",
            nominal.dark(),
            nominal.wrong(),
            nominal.scans.len()
        ),
    );

    let k_levels = levels_of("k-grid misalignment");
    check(
        "a k-step scale error is a depth scale error",
        k_levels.iter().all(|r| {
            let expected = r.sensor.dk_scale_frac * mean(r.scans.iter().map(|s| s.shown_um));
            ((r.shift_um() - expected).abs() <= 1.5 * dz)
                && (r.shift_um() * r.sensor.dk_scale_frac > 0.0)
        }),
        format!(
            "the shift follows z*eps within 1.5 bins and takes eps's sign, over {} levels",
            k_levels.len()
        ),
    );

    let skew_levels = levels_of("k-grid nonlinearity");
    check(
        "a k-grid nonlinearity spends the return and barely moves the depth",
        skew_levels.iter().all(|r| {
            r.mean_peak_frac() < nominal.mean_peak_frac()
                && (r.sensor.k_skew_frac > 0.05 || r.shift_um().abs() <= 1.5 * dz)
        }),
        format!(
            "the peak fraction falls below the nominal {:.3} at every level, and the shift \
            stays inside 1.5 bins up to 5 %",
            nominal.mean_peak_frac()
        ),
    );

    let noise_levels = levels_of("noise");
    check(
        "noise widens the depth and does not bias it",
        noise_levels.iter().all(|r| {
            (r.sensor.noise_rel > 0.5 || r.shift_um().abs() <= 1.0 * dz)
                && r.scatter_um() + 1e-9 >= nominal.scatter_um()
        }),
        format!(
            "the scatter never falls below the nominal {:.1} um, and the shift stays inside \
            1 bin up to 50 % noise",
            nominal.scatter_um()
        ),
    );

    let bias_levels = levels_of("calibration bias");
    check(
        "a calibration bias moves the report exactly and the chain's own measurement not at all",
        bias_levels.iter().all(|r| {
            ((r.shift_um() - r.sensor.calibration_bias_um).abs() <= 1.5 * dz)
                && ((r.mean_measured_um() - mean(r.scans.iter().map(|s| s.shown_um))).abs()
                    <= 1.5 * dz)
        }),
        format!(
            "the reported shift follows the bias within 1.5 bins while measured - shown stays \
            inside 1.5 bins, over {} levels",
            bias_levels.len()
        ),
    );

    let bin_levels = levels_of("depth-bin quantisation");
    check(
        "the depth bin quantises the report and trades range for resolution",
        bin_levels.iter().all(|r| {
            let bin_um = r.sensor.depth_bin_um;
            let whole = r.scans.iter().filter(|s| s.reported_um.is_some()).all(|s| {
                let reported = s.reported_um.unwrap();
                ((reported / bin_um).round() * bin_um - reported).abs() < 1e-9
            });
            whole && (bin_um >= f64::from(LOOP_DEPTH_BIN_UM) || r.clamped_frac() >= 0.9)
        }),
        format!(
            "every reported depth is a whole multiple of its bin, and the 4 um bin clamps at \
            least 90 % of the seam (range {:.0} um against a {:.1} um keyhole)",
            Sensor::nominal()
                .with_depth_bin_um(4.0)
                .range_um(LOOP_MESH_N),
            nominal.mean_reported_um()
        ),
    );

    check(
        "the chain answered every A-scan of every run, and the queue kept up",
        runs.iter().all(|(_, levels)| {
            levels.iter().all(|r| {
                r.scans.len() == WINDOWS * WINDOW
                    && r.windows.len() == WINDOWS
                    && r.windows.iter().map(|w| w.drops).sum::<usize>() == 0
            })
        }),
        format!(
            "{} A-scans and {WINDOWS} windows per run, 0 drops",
            WINDOWS * WINDOW
        ),
    );

    check(
        "no axis here silences the station",
        runs.iter()
            .all(|(_, levels)| levels.iter().all(|r| r.dark() == 0)),
        "0 dark A-scans on every row: these errors move a depth, they do not remove the return"
            .to_string(),
    );

    check(
        "the station reproduces itself",
        replay.scans.len() == nominal.scans.len()
            && replay.scans.iter().zip(&nominal.scans).all(|(a, b)| {
                a.reported_um == b.reported_um && a.class == b.class && a.peak_amp == b.peak_amp
            })
            && replay
                .windows
                .iter()
                .zip(&nominal.windows)
                .all(|(a, b)| a.action.laser_power_w == b.action.laser_power_w),
        "the nominal seam run twice: identical depths, peaks, classes and actions".to_string(),
    );

    let worst_wrong = runs
        .iter()
        .flat_map(|(_, levels)| levels.iter().map(|r| r.wrong()))
        .max()
        .unwrap_or(0);
    check(
        "the sweep exercises something",
        worst_wrong > 0,
        format!("{worst_wrong} wrong-depth A-scans on the worst row"),
    );

    if !failures.is_empty() {
        panic!(
            "the error-propagation checks failed:\n  - {}",
            failures.join("\n  - ")
        );
    }
    println!();
}

/// The cost of the run, measured and not a benchmark.
fn print_cost(started: Instant, runs_s: f64, runs: &[(&Axis, Vec<Run>)]) {
    let levels: usize = runs.iter().map(|(_, levels)| levels.len()).sum();
    let ascans = (levels + 2) * WINDOWS * WINDOW;
    println!("5. Cost, measured on this machine and not a benchmark");
    println!();
    println!(
        "     {} runs ({} swept levels + the nominal run and its replay), {WINDOWS} x \
        {WINDOW} = {} A-scans each, {ascans} A-scans in all",
        levels + 2,
        levels,
        WINDOWS * WINDOW
    );
    println!(
        "     {runs_s:.1} s for the runs, {:.1} s for the whole example",
        started.elapsed().as_secs_f64()
    );
    println!();
}
// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The bench every test writes on: the loop's own mesh and the nominal
    /// sensor, so a test asserts the same chain the printout runs on.
    fn mesh() -> fpgasim::SimConfig {
        LoopConfig::new(reference_recipe()).mesh
    }

    /// One A-scan through the chain: the peak bin and amplitude the station
    /// would read.
    fn measure(sensor: Sensor, depth_um: f64, seed: u64) -> (usize, f64, bool) {
        let mesh = mesh();
        let mut oct = VirtualOct::new(mesh.n, sensor, seed);
        let (scan, clamped) = oct.ascan(depth_um);
        let report = run_pipeline(
            &mesh,
            &[scan],
            (depth_um / sensor.depth_bin_um).round() as usize,
            250_000.0,
            0.0,
            1,
        );
        let step = &report.steps[0];
        (step.peak_bin, step.peak_amp, clamped)
    }

    /// `dz = pi / (n_g dk N)`: one depth bin is exactly one FFT bin.
    #[test]
    fn the_k_grid_is_derived_from_the_depth_bin() {
        let n = 256;
        for dz in [4.0, 8.0, 16.0, 32.0] {
            let sensor = Sensor::nominal().with_depth_bin_um(dz);
            let dk = sensor.dk_per_um(n);
            assert!(
                ((PI / (GROUP_INDEX * dk * n as f64)) - dz).abs() < 1e-12,
                "dz {dz}: the k-grid does not close on the depth bin"
            );
            assert!(
                sensor.band_nm(n).1 > sensor.band_nm(n).0,
                "dz {dz}: an empty band"
            );
        }
    }

    /// A k-step scale error is a depth **scale** error: it moves the depth by
    /// `z·eps`, in the direction of `eps`, and it grows with the depth.
    #[test]
    fn a_k_grid_misalignment_is_a_depth_scale_error() {
        let nominal = Sensor::nominal();
        let dz = nominal.depth_bin_um;
        let (bin, _, _) = measure(nominal, 640.0, 1);
        assert_eq!(
            bin, 80,
            "an aligned grid returns the depth it was written at"
        );
        for eps in [0.02, -0.02] {
            let (shifted, _, _) = measure(nominal.with_dk_scale_frac(eps), 640.0, 1);
            // The FFT reports the *nearest bin* to `z·(1+eps)`, so the peak sits
            // within half a bin of the scaled depth and no closer.
            let scaled = 640.0 / dz * (1.0 + eps);
            assert!(
                (shifted as f64 - scaled).abs() <= 0.5,
                "eps {eps}: the peak {shifted} is not the nearest bin to {scaled}"
            );
            let moved = (shifted as f64 - bin as f64) * dz;
            assert!(
                ((moved - 640.0 * eps).abs() <= 1.5 * dz) && moved * eps > 0.0,
                "eps {eps}: moved {moved} um, expected {} um",
                640.0 * eps
            );
        }
        // ... and it grows with the depth: the same error is worth half as much
        // at half the depth.
        let (shallow, _, _) = measure(nominal.with_dk_scale_frac(0.02), 320.0, 1);
        assert_eq!(
            shallow, 41,
            "eps +2 %: 320 um moves by one bin, 640 um by two"
        );
    }

    /// A k-grid nonlinearity does not move the depth much — it spends the
    /// return: the peak drops, monotonically in the nonlinearity.
    #[test]
    fn a_k_grid_nonlinearity_spends_the_return() {
        let nominal = Sensor::nominal();
        let (bin, full, _) = measure(nominal, 640.0, 1);
        let mut last = full;
        for nu in [0.01, 0.02, 0.05] {
            let (shifted, amp, _) = measure(nominal.with_k_skew_frac(nu), 640.0, 1);
            assert_eq!(shifted, bin, "nu {nu}: a nonlinearity moved the depth");
            assert!(
                amp < last,
                "nu {nu}: the peak {amp} did not fall below {last}"
            );
            last = amp;
        }
        // Past a few per cent the keyhole's peak falls under the surface return
        // at bin 0, which a zero-depth reflector keeps because it has no
        // frequency to chirp — and then the chain reports a *wrong* depth, not a
        // dark A-scan.
        let (collapsed, amp, _) = measure(nominal.with_k_skew_frac(0.10), 640.0, 1);
        assert_eq!(
            collapsed, 0,
            "a strong nonlinearity hands the peak to bin 0"
        );
        assert!(amp > 0.0, "the surface return is a peak, not silence");
    }

    /// Noise is a precision term, not an accuracy term: it widens the scatter
    /// and leaves the mean depth where it was.
    #[test]
    fn noise_widens_the_depth_and_does_not_bias_it() {
        let nominal = Sensor::nominal();
        let dz = nominal.depth_bin_um;
        // 636 um sits half a bin from 80: the peak's own bin is then the one
        // thing a small perturbation can change, which is what makes the scatter
        // measurable at all — at 640 um the depth is a whole bin and no noise
        // level below the peak's own amplitude moves it.
        let depths = |noise: f64| -> Vec<f64> {
            (0..16)
                .map(|seed| measure(nominal.with_noise_rel(noise), 636.0, seed).0 as f64 * dz)
                .collect()
        };
        let quiet = depths(0.01);
        let loud = depths(0.50);
        let mean_of = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        assert!(
            (mean_of(&loud) - mean_of(&quiet)).abs() <= dz,
            "noise biased the depth by {} um",
            mean_of(&loud) - mean_of(&quiet)
        );
        let var = |v: &[f64]| {
            let m = mean_of(v);
            v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / v.len() as f64
        };
        assert!(
            var(&loud) > var(&quiet),
            "the scatter did not grow: {} against {}",
            var(&loud),
            var(&quiet)
        );
    }

    /// Common random numbers: the same seed reproduces an A-scan bit for bit,
    /// and a noise level scales the *same* deviates, so two levels differ only
    /// where the level says so.
    #[test]
    fn the_noise_is_common_random_numbers() {
        let nominal = Sensor::nominal();
        let scan = |noise: f64| {
            let mut oct = VirtualOct::new(256, nominal.with_noise_rel(noise), NOISE_SEED);
            oct.ascan(640.0).0
        };
        assert_eq!(scan(0.01), scan(0.01), "the same seed did not reproduce");
        let clean = scan(0.0);
        let quiet = scan(0.01);
        let loud = scan(0.02);
        for i in 0..256 {
            let a = quiet[i] - clean[i];
            let b = loud[i] - clean[i];
            assert!(
                (b - 2.0 * a).abs() < 1e-12,
                "k-sample {i}: not the same deviates"
            );
        }
    }

    /// A calibration bias moves the reported number and nothing upstream of it:
    /// the chain's own measurement is untouched.
    #[test]
    fn a_calibration_bias_moves_the_report_and_nothing_upstream_of_it() {
        let nominal = Sensor::nominal();
        let dz = nominal.depth_bin_um;
        let (bin, amp, _) = measure(nominal.with_calibration_bias_um(160.0), 640.0, 1);
        assert_eq!(bin, 80, "the bias leaked into the chain's measurement");
        assert!(amp > 0.0);
        let measured = bin as f64 * dz;
        let reported = measured + 160.0;
        assert_eq!(reported, 800.0, "the bias must land on the report exactly");
        // ... and the reported depth is still a whole multiple of the bin only
        // when the bias is: a bias that is not a whole number of bins lands
        // between two bins, which is what the station then rounds.
        assert!((reported / dz).fract() == 0.0, "160 um is 20 bins of 8 um");
    }

    /// The depth bin quantises the report, and a finer bin buys resolution with
    /// range: at 4 µm the 256-point transform images 460.8 µm, so a 640 µm
    /// keyhole is clamped — saturated, not measured.
    #[test]
    fn the_depth_bin_quantises_the_report_and_trades_range_for_resolution() {
        let nominal = Sensor::nominal();
        let (_, _, clamped) = measure(nominal, 640.0, 1);
        assert!(!clamped, "8 um images 640 um");
        for dz in [8.0, 16.0, 32.0] {
            let sensor = nominal.with_depth_bin_um(dz);
            let (bin, _, clamped) = measure(sensor, 640.0, 1);
            assert!(!clamped, "dz {dz}: the setpoint left the imaged range");
            let reported = bin as f64 * dz;
            assert!(
                (reported - 640.0).abs() <= dz / 2.0 + 1e-9,
                "dz {dz}: reported {reported} um, more than half a bin from 640 um"
            );
        }
        let fine = nominal.with_depth_bin_um(4.0);
        assert_eq!(fine.range_um(256), 460.8, "a finer bin is a narrower range");
        let (bin, _, clamped) = measure(fine, 640.0, 1);
        assert!(clamped, "4 um cannot image 640 um and must say so");
        assert_eq!(
            bin as f64 * 4.0,
            460.0,
            "the clamp lands on the last imageable bin"
        );
    }

    /// The station reports no depth below the dark floor and a whole depth above
    /// it: the rule's scale is the bench's own full return, not the error's.
    #[test]
    fn the_dark_rule_sits_between_noise_and_a_full_return() {
        let nominal = Sensor::nominal();
        let mesh = mesh();
        let mut probe = VirtualOct::new(mesh.n, nominal.aligned_and_noise_free(), NOISE_SEED);
        let (ideal, _) = probe.ascan(640.0);
        let full = run_pipeline(&mesh, &[ideal], 80, 250_000.0, 0.0, 1).steps[0].peak_amp;
        assert!(full > 0.0, "the bench must return a peak at the setpoint");
        let floor = MIN_MEASURABLE_FRACTION * full;
        // A silent A-scan has no peak at all, and a full return clears the floor
        // by two orders of magnitude: the rule rejects the one and keeps the
        // other with a margin, which is what makes it a rule.
        let silence = vec![0.0; mesh.n];
        let step = &run_pipeline(&mesh, &[silence], 80, 250_000.0, 0.0, 1).steps[0];
        assert!(step.peak_amp < floor, "silence cleared the dark floor");
        assert!(
            full / floor >= 100.0,
            "the rule keeps a full return by 100x"
        );
    }

    /// The law acts on the *reported* depth, so a calibration bias becomes a
    /// control action the loop cannot see: +160 µm reads as "deeper than
    /// target", which is less power and more travel.
    #[test]
    fn the_law_acts_on_the_reported_depth() {
        let nominal = Sensor::nominal();
        let dz = nominal.depth_bin_um;
        let target = (640.0 / dz).round() as usize;
        let profile = |reported_um: f64| DepthProfile {
            bins: Vec::new(),
            peak_bin: (reported_um / dz).round() as usize,
            peak_amp: 1.0,
        };
        let base = control::step(&profile(640.0), target, 650.0, 175.0);
        assert!(
            base.is_base(650.0, 175.0),
            "on target the law holds the operating point"
        );
        let biased = control::step(&profile(800.0), target, 650.0, 175.0);
        assert!(
            biased.laser_power_w < base.laser_power_w,
            "a deeper report must ask for less power, got {}",
            biased.laser_power_w
        );
        assert_eq!(biased.defect.as_deref(), Some(control::DEFECT_DEEP));
        // 160 um is 20 bins, and the law's gain is per bin.
        let expected = (650.0 * (1.0 - 20.0 * GAIN_PER_BIN)).max(0.0);
        assert!((biased.laser_power_w - expected).abs() < 1e-9);
    }

    /// A sensor model is refused before it can write a meaningless A-scan.
    #[test]
    fn a_meaningless_sensor_is_refused() {
        let nominal = Sensor::nominal();
        for bad in [
            nominal.with_depth_bin_um(0.0),
            nominal.with_depth_bin_um(f64::NAN),
            nominal.with_noise_rel(-1.0),
            nominal.with_dk_scale_frac(-1.0),
            nominal.with_k_skew_frac(f64::INFINITY),
        ] {
            assert!(std::panic::catch_unwind(|| bad.validate()).is_err());
        }
        nominal.validate();
    }
}
