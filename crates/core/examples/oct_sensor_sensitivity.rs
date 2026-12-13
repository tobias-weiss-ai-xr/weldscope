//! **OCT sensor sensitivity sweep** — a software-only band over labelled
//! sensor assumptions.
//!
//! ```text
//! cargo run -q -p core --example oct_sensor_sensitivity
//! ```
//!
//! # What this is
//!
//! The virtual OCT bench (`virtual_oct_bench.rs`) asks whether the depth chain
//! returns the depth it was given when **every** model choice is *shared*
//! between the generator and the extractor. This example asks the next
//! question: *how far does the recovered depth move when a labelled sensor
//! assumption is wrong by a stated amount?*
//!
//! It writes the **same six synthetic targets** through the **same** real
//! chain (`SdOct::with_grid` → reference subtraction → k-resampling → Hann →
//! real FFT → log-compressed depth profile → `peak_depth`) and sweeps one
//! labelled assumption at a time around its nominal value:
//!
//! | Axis swept | What is perturbed | Labelled values |
//! |---|---|---|
//! | k-grid misalignment | the pixel→wavelength span the k-grid *believes*, while the interferogram is written on the true pixel grid | −2 %, −1 %, nominal, +1 %, +2 % |
//! | detector noise | read noise `σ_read` and shot noise `σ² = α·S`, scaled together | 0.2×, 1×, 3×, 5× the nominal level |
//! | source noise | multiplicative per-pixel source fluctuation, independent in the sample and the reference arm | 0 %, 0.2 %, 1 %, 3 % of the source level |
//! | sample-arm refractive index | the group index that *writes* the round-trip phase, while the depth scale keeps assuming 1.5 | 1.44 … 1.56 in steps of 0.03 |
//! | calibration bias | the depth-scale factor and the zero offset a (biased) depth calibration would apply | scale 0.99 / 1.00 / 1.01, offset −20 / 0 / +20 µm |
//!
//! Every value in that table is a labelled model choice typed into this file.
//! None is a measured constant, a datasheet figure or a calibration.
//!
//! # What this is not
//!
//! * **Synthetic.** Every A-scan is generated in-process. No measured k-grid,
//!   no measured spectrum, no reference artefact, no cross-section and no weld
//!   is anywhere in this file.
//! * **Not calibrated.** Nothing is compared with a real instrument, so the
//!   shifts below are *diagnostics of labelled model choices*: **not** a depth
//!   calibration, **not** a sensor accuracy and **not** a validation.
//! * **Not measurement uncertainty.** The band is the envelope of the sweep,
//!   i.e. the spread this *model* produces when its own labels are moved. It
//!   is not a coverage claim, has no probability attached to it, and says
//!   nothing about any physical instrument.
//! * **No hardware validation.** No camera, no spectrometer, no source, no
//!   FPGA and no acquisition was involved in any number below.
//! * **No predicted weld penetration.** The targets are numbers typed into a
//!   constant, not weld pools.

use core::{SdOct, PAD_LEN, SPEC_BINS};

// ---------------------------------------------------------------------------
// Nominal sensor: every value a labelled model choice (`assumption`).
// ---------------------------------------------------------------------------

/// Native spectrometer pixel count: the repo's reference mesh length.
const N: usize = SPEC_BINS;

/// True wavelength at pixel 0 (longest) and at pixel `N - 1` (shortest), in nm.
/// Wavelength *decreases* with the pixel index, so `k` increases with it.
const LAMBDA_MAX_NM: f64 = 860.0;
const LAMBDA_MIN_NM: f64 = 820.0;

/// Centre wavelength and FWHM bandwidth of the synthetic source, in nm.
const LAMBDA0_NM: f64 = 840.0;
const SOURCE_FWHM_NM: f64 = 20.0;

/// Group refractive index of the synthetic sample arm: the value the depth
/// scale *assumes* when it converts an FFT bin into µm.
const GROUP_INDEX: f64 = 1.5;

/// Sample-arm reflectivity, as a fraction of the source DC term.
const REFLECTIVITY: f64 = 0.35;

/// Detector read noise (fraction of the mean source level), shot-noise
/// coefficient (`σ² = α·S`) and multiplicative source noise (fraction of the
/// source level, per pixel, independent in the two arms).
const READ_NOISE_REL: f64 = 0.01;
const SHOT_NOISE_REL: f64 = 0.001;
const SOURCE_NOISE_REL: f64 = 0.002;

/// The known synthetic depths every variant is run at, in µm.
const TARGETS_UM: [f64; 6] = [250.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0];

/// Independent noise realisations per target and variant.
const NOISE_SEEDS: u64 = 8;

/// Half width of the depth gate the peak is searched in, in depth bins. Wide
/// enough that the swept systematics stay inside it at every target.
const GATE_HALF_WIDTH: usize = 40;

/// Depth bins ignored by the gate: the reference-subtraction residual and the
/// window skirt live there, no target does.
const DC_GUARD: usize = 8;

const PI: f64 = std::f64::consts::PI;
const LN_2: f64 = std::f64::consts::LN_2;

// ---------------------------------------------------------------------------
// The true synthetic front end: pixel grid and source spectrum. Shared by
// every variant, so a variant moves one label and nothing else.
// ---------------------------------------------------------------------------

struct Bench {
    /// `k = 2π/λ` in µm⁻¹ at every native pixel.
    k_per_um: Vec<f64>,
    /// Source envelope on the native pixel grid, normalised to mean 1.
    source: Vec<f64>,
}

impl Bench {
    fn build() -> Self {
        let dlam_nm = (LAMBDA_MAX_NM - LAMBDA_MIN_NM) / (N as f64 - 1.0);
        let lambda_nm: Vec<f64> = (0..N).map(|i| LAMBDA_MAX_NM - i as f64 * dlam_nm).collect();
        let k_per_um: Vec<f64> = lambda_nm.iter().map(|l| 2.0 * PI / (*l / 1000.0)).collect();
        // Gaussian source spectrum, normalised so the mean level is 1.0.
        let mut source: Vec<f64> = lambda_nm
            .iter()
            .map(|l| (-4.0 * LN_2 * ((l - LAMBDA0_NM) / SOURCE_FWHM_NM).powi(2)).exp())
            .collect();
        let mean = source.iter().sum::<f64>() / N as f64;
        for s in source.iter_mut() {
            *s /= mean;
        }
        Bench { k_per_um, source }
    }
}

// ---------------------------------------------------------------------------
// One labelled set of sensor assumptions. The nominal set is the reference
// every variant is compared against; a variant moves exactly one axis.
// ---------------------------------------------------------------------------

struct Sensor {
    /// Axis name this variant belongs to.
    axis: &'static str,
    /// Human-readable value of the swept label.
    variant: String,
    /// Group index that *writes* the round-trip phase `2·n·z·k`.
    n_true: f64,
    /// Group index the depth scale *assumes* when it converts bins to µm.
    n_assumed: f64,
    read_noise_rel: f64,
    shot_noise_rel: f64,
    source_noise_rel: f64,
    /// Multiplicative depth-scale calibration bias (1.0 = unbiased).
    scale_bias: f64,
    /// Additive depth-offset calibration bias, in µm.
    offset_bias_um: f64,
    /// Pixel→wavelength span the k-grid *believes* (nm), longest and shortest.
    grid_lambda_max_nm: f64,
    grid_lambda_min_nm: f64,
}

impl Sensor {
    /// Every label at its nominal value: the reference of the sweep.
    fn nominal() -> Self {
        Sensor {
            axis: "nominal",
            variant: "all labels nominal".to_string(),
            n_true: GROUP_INDEX,
            n_assumed: GROUP_INDEX,
            read_noise_rel: READ_NOISE_REL,
            shot_noise_rel: SHOT_NOISE_REL,
            source_noise_rel: SOURCE_NOISE_REL,
            scale_bias: 1.0,
            offset_bias_um: 0.0,
            grid_lambda_max_nm: LAMBDA_MAX_NM,
            grid_lambda_min_nm: LAMBDA_MIN_NM,
        }
    }

    /// A nominal sensor with one axis moved.
    fn variant(axis: &'static str, variant: String, set: impl FnOnce(&mut Sensor)) -> Self {
        let mut s = Sensor::nominal();
        s.axis = axis;
        s.variant = variant;
        set(&mut s);
        s
    }

    /// `k` at the two ends of the *believed* spectrometer span, in µm⁻¹.
    fn believed_k_span(&self) -> (f64, f64) {
        let k_min = 2.0 * PI / (self.grid_lambda_max_nm / 1000.0);
        let k_max = 2.0 * PI / (self.grid_lambda_min_nm / 1000.0);
        (k_min, k_max)
    }

    /// The k-grid handed to `SdOct::with_grid`: for every uniform-k output
    /// sample, the fractional index of the native pixel it is taken from. It
    /// is built from the *believed* pixel→wavelength mapping, which is what a
    /// misaligned k-grid calibration gets wrong: it asks for pixels that do
    /// not line up with the real ones, and the outermost samples clamp to the
    /// array edges exactly as a real misaligned calibration would.
    fn believed_grid(&self) -> Vec<f32> {
        let (k_min, k_max) = self.believed_k_span();
        let dk = (k_max - k_min) / (N as f64 - 1.0);
        (0..N)
            .map(|j| {
                let lam_j_nm = 2.0 * PI / (k_min + j as f64 * dk) * 1000.0;
                ((LAMBDA_MAX_NM - lam_j_nm) / self.dlam()).clamp(0.0, (N - 1) as f64) as f32
            })
            .collect()
    }

    /// Pixel pitch of the believed mapping, in nm.
    fn dlam(&self) -> f64 {
        (self.grid_lambda_max_nm - self.grid_lambda_min_nm) / (N as f64 - 1.0)
    }

    /// Depth per FFT bin, **derived** from the believed k-grid and the assumed
    /// index — never typed in, never fitted to a target.
    fn depth_bin_um(&self) -> f64 {
        let (k_min, k_max) = self.believed_k_span();
        let dk = (k_max - k_min) / (N as f64 - 1.0);
        PI / (self.n_assumed * dk * N as f64)
    }

    /// Bin→µm conversion the chain would report, calibration bias included.
    fn depth_of_bin(&self, bin: f64) -> f64 {
        self.offset_bias_um + self.scale_bias * bin * self.depth_bin_um()
    }
}

// ---------------------------------------------------------------------------
// Deterministic noise: a tiny LCG + Box-Muller, so the sweep needs no
// dependency and the same numbers come out on every run.
// ---------------------------------------------------------------------------

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Lcg(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }

    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as f64 + 0.5) / 4_294_967_296.0
    }

    /// Standard normal deviate (Box-Muller).
    fn gauss(&mut self) -> f64 {
        let u1 = self.unit().max(1e-12);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
    }
}

// ---------------------------------------------------------------------------
// Synthetic A-scans and one measurement
// ---------------------------------------------------------------------------

/// One synthetic A-scan plus its synthetic reference A-scan, written with the
/// sensor's own labels.
///
/// Detector noise (read + shot) and source noise are added *independently* to
/// the sample A-scan and to the reference A-scan, because a real background is
/// a second acquisition, not the same noise subtracted from itself.
fn synthetic_ascan(bench: &Bench, s: &Sensor, depth_um: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut rng = Lcg::new(seed);
    let mut sample = Vec::with_capacity(N);
    let mut reference = Vec::with_capacity(N);
    for i in 0..N {
        let src = bench.source[i];
        // Source noise: an independent multiplicative fluctuation per pixel.
        let src_sample = src * (1.0 + s.source_noise_rel * rng.gauss());
        let src_reference = src * (1.0 + s.source_noise_rel * rng.gauss());
        let phase = 2.0 * s.n_true * depth_um * bench.k_per_um[i];
        let clean = src_sample * (1.0 + REFLECTIVITY * phase.cos());
        let sigma_sample = (s.read_noise_rel.powi(2) + s.shot_noise_rel * clean.max(0.0)).sqrt();
        let sigma_ref =
            (s.read_noise_rel.powi(2) + s.shot_noise_rel * src_reference.max(0.0)).sqrt();
        sample.push((clean + sigma_sample * rng.gauss()) as f32);
        reference.push((src_reference + sigma_ref * rng.gauss()) as f32);
    }
    (sample, reference)
}

/// Gate window `[gmin, gmax)` around an expected depth, in bins, using the
/// depth scale the sensor *believes*.
fn gate(depth_bin_um: f64, depth_um: f64, depth_bins: usize) -> (usize, usize) {
    let expected = depth_um / depth_bin_um;
    let gmin = (expected as usize)
        .saturating_sub(GATE_HALF_WIDTH)
        .max(DC_GUARD);
    let gmax = ((expected as usize) + GATE_HALF_WIDTH).min(depth_bins);
    (gmin, gmax)
}

/// Peak level above the profile's median floor, in dB.
fn prominence_db(profile: &[f32], gmin: usize, gmax: usize) -> f64 {
    let mut floor: Vec<f32> = profile
        .iter()
        .enumerate()
        .filter(|(i, _)| *i >= DC_GUARD && (*i < gmin || *i >= gmax))
        .map(|(_, v)| *v)
        .collect();
    floor.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = floor.get(floor.len() / 2).copied().unwrap_or(0.0) as f64;
    let peak = profile[gmin..gmax].iter().copied().fold(f32::MIN, f32::max) as f64;
    peak - median
}

/// Recovered depth of one synthetic A-scan, in µm, calibration bias included.
fn measure(bench: &Bench, s: &Sensor, depth_um: f64, seed: u64) -> (f64, f64) {
    let (sample, reference) = synthetic_ascan(bench, s, depth_um, seed);
    let grid = s.believed_grid();
    let depth_bin_um = s.depth_bin_um();
    let mut oct = SdOct::with_grid(N, PAD_LEN, reference, grid);
    let mut profile = vec![0.0; oct.depth_bins];
    oct.process(&sample, &mut profile);

    let (gmin, gmax) = gate(depth_bin_um, depth_um, oct.depth_bins);
    let bin = oct
        .peak_depth(&profile, gmin, gmax)
        .unwrap_or_else(|| panic!("no peak in [{gmin}, {gmax}) for {depth_um} um"));
    (
        s.depth_of_bin(bin as f64),
        prominence_db(&profile, gmin, gmax),
    )
}

/// Mean recovered depth over `NOISE_SEEDS` realisations, its scatter and the
/// mean peak prominence of one (sensor, target) pair.
fn mean_depth(bench: &Bench, s: &Sensor, depth_um: f64, seeds: u64) -> (f64, f64, f64) {
    let mut depths = Vec::with_capacity(seeds as usize);
    let mut prominence = 0.0f64;
    for k in 0..seeds {
        let (d, p) = measure(bench, s, depth_um, 9000 + 131 * k);
        depths.push(d);
        prominence += p;
    }
    let n = depths.len() as f64;
    let mean = depths.iter().sum::<f64>() / n;
    let var = depths.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (mean, var.sqrt(), prominence / n)
}

// ---------------------------------------------------------------------------
// The sweep
// ---------------------------------------------------------------------------

const AXIS_KGRID: &str = "k-grid misalignment";
const AXIS_DETECTOR: &str = "detector noise";
const AXIS_SOURCE: &str = "source noise";
const AXIS_INDEX: &str = "sample-arm refractive index";
const AXIS_CALIBRATION: &str = "calibration bias";

/// The nominal sensor plus every variant: one labelled axis moved at a time.
fn sweep() -> Vec<Sensor> {
    let mut v = vec![Sensor::nominal()];

    // 1. k-grid misalignment: the span the k-grid believes is off by up to 2 %,
    //    while the interferogram keeps being written on the true pixel grid.
    for pct in [-2.0, -1.0, 1.0, 2.0] {
        let f = 1.0 + pct / 100.0;
        v.push(Sensor::variant(
            AXIS_KGRID,
            format!("believed span {pct:+.0}%"),
            |s| {
                s.grid_lambda_max_nm = LAMBDA0_NM + (LAMBDA_MAX_NM - LAMBDA0_NM) * f;
                s.grid_lambda_min_nm = LAMBDA0_NM - (LAMBDA0_NM - LAMBDA_MIN_NM) * f;
            },
        ));
    }

    // 2. detector noise: read and shot noise scaled together.
    for scale in [0.2, 3.0, 5.0] {
        v.push(Sensor::variant(
            AXIS_DETECTOR,
            format!("read+shot x{scale:.1}"),
            |s| {
                s.read_noise_rel = READ_NOISE_REL * scale;
                s.shot_noise_rel = SHOT_NOISE_REL * scale;
            },
        ));
    }

    // 3. source noise: multiplicative per-pixel source fluctuation.
    for rel in [0.0, 0.002, 0.01, 0.03] {
        v.push(Sensor::variant(
            AXIS_SOURCE,
            format!("{:.1}% of the source level", 100.0 * rel),
            |s| {
                s.source_noise_rel = rel;
            },
        ));
    }

    // 4. sample-arm refractive index: the written phase moves, the depth scale
    //    keeps assuming 1.5, so the label no longer cancels.
    for n in [1.44, 1.47, 1.53, 1.56] {
        v.push(Sensor::variant(
            AXIS_INDEX,
            format!("n = {n:.2} written, 1.50 assumed"),
            |s| {
                s.n_true = n;
                s.n_assumed = GROUP_INDEX;
            },
        ));
    }

    // 5. calibration bias: the depth-scale factor and the zero offset a biased
    //    depth calibration would apply to every reported depth.
    for scale in [0.99, 1.01] {
        v.push(Sensor::variant(
            AXIS_CALIBRATION,
            format!("scale x{scale:.2}"),
            |s| {
                s.scale_bias = scale;
            },
        ));
    }
    for off in [-20.0, 20.0] {
        v.push(Sensor::variant(
            AXIS_CALIBRATION,
            format!("offset {off:+.0} um"),
            |s| {
                s.offset_bias_um = off;
            },
        ));
    }

    v
}

/// What one variant produced over the shared synthetic targets.
struct Variant {
    sensor: Sensor,
    /// Mean recovered depth per target, in µm.
    depths_um: Vec<f64>,
    /// Depth shift per target: `recovered - known`, in µm.
    shifts_um: Vec<f64>,
    /// Noise scatter per target, in µm.
    scatter_um: Vec<f64>,
    /// Mean peak prominence per target, in dB.
    prominence_db: Vec<f64>,
}

impl Variant {
    fn run(bench: &Bench, sensor: Sensor, targets: &[f64], seeds: u64) -> Self {
        let mut depths_um = Vec::with_capacity(targets.len());
        let mut shifts_um = Vec::with_capacity(targets.len());
        let mut scatter_um = Vec::with_capacity(targets.len());
        let mut prominence_db = Vec::with_capacity(targets.len());
        for &z in targets.iter() {
            let (d, sc, p) = mean_depth(bench, &sensor, z, seeds);
            depths_um.push(d);
            shifts_um.push(d - z);
            scatter_um.push(sc);
            prominence_db.push(p);
        }
        Variant {
            sensor,
            depths_um,
            shifts_um,
            scatter_um,
            prominence_db,
        }
    }

    fn min_shift(&self) -> f64 {
        self.shifts_um.iter().copied().fold(f64::INFINITY, f64::min)
    }

    fn max_shift(&self) -> f64 {
        self.shifts_um
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
    }

    fn worst_abs_shift(&self) -> f64 {
        self.shifts_um.iter().map(|s| s.abs()).fold(0.0, f64::max)
    }

    fn worst_scatter(&self) -> f64 {
        self.scatter_um.iter().copied().fold(0.0, f64::max)
    }

    /// Weakest peak prominence over the targets, in dB.
    fn worst_prominence_db(&self) -> f64 {
        self.prominence_db
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
    }
}

fn main() {
    let bench = Bench::build();
    let nominal = Sensor::nominal();
    let depth_bin_um = nominal.depth_bin_um();
    let half_bin_um = 0.5 * depth_bin_um;
    let variants: Vec<Variant> = sweep()
        .into_iter()
        .map(|s| Variant::run(&bench, s, &TARGETS_UM, NOISE_SEEDS))
        .collect();

    println!("WeldScope OCT sensor sensitivity sweep (software only, synthetic targets)");
    println!("  question    : how far does the recovered depth move when a labelled sensor");
    println!("                assumption is wrong by a stated amount?");
    println!("  chain       : core::SdOct::with_grid -> process -> peak_depth ({N} pixels, {PAD_LEN} zero-pad)");
    println!(
        "  targets     : same {} synthetic depths for every variant",
        TARGETS_UM.len()
    );
    println!("  realisations: {NOISE_SEEDS} independent noise seeds per target and variant");
    println!(
        "  depth bin   : {depth_bin_um:.4} um at the nominal labels (derived, pi / (n * dk * N))"
    );
    println!("  nominal     : n = {GROUP_INDEX}, read noise {:.2}%, shot noise {:.2}%, source noise {:.2}%,",
        100.0 * READ_NOISE_REL, 100.0 * SHOT_NOISE_REL, 100.0 * SOURCE_NOISE_REL);
    println!("                believed pixel->wavelength span {LAMBDA_MAX_NM}-{LAMBDA_MIN_NM} nm, unbiased depth scale");
    println!();

    // ---- the sweep table ---------------------------------------------------
    println!(
        "SENSITIVITY SWEEP: one labelled axis moved at a time (depth shift = recovered - known)"
    );
    println!(
        "  {:<30} {:<28} {:>11} {:>11} {:>13} {:>9} {:>9}",
        "axis", "label", "shift min", "shift max", "worst |shift|", "scatter", "promin."
    );
    println!(
        "  {:<30} {:<28} {:>11} {:>11} {:>13} {:>9} {:>9}",
        "", "", "um", "um", "um", "um", "dB"
    );
    let mut worst_overall = 0.0f64;
    for v in &variants {
        worst_overall = worst_overall.max(v.worst_abs_shift());
        println!(
            "  {:<30} {:<28} {:>+11.2} {:>+11.2} {:>13.2} {:>9.3} {:>9.1}",
            v.sensor.axis,
            v.sensor.variant,
            v.min_shift(),
            v.max_shift(),
            v.worst_abs_shift(),
            v.worst_scatter(),
            v.worst_prominence_db()
        );
    }
    println!();

    // ---- the band, per target ---------------------------------------------
    let band_min: Vec<f64> = (0..TARGETS_UM.len())
        .map(|i| {
            variants
                .iter()
                .map(|v| v.shifts_um[i])
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    let band_max: Vec<f64> = (0..TARGETS_UM.len())
        .map(|i| {
            variants
                .iter()
                .map(|v| v.shifts_um[i])
                .fold(f64::NEG_INFINITY, f64::max)
        })
        .collect();
    let nominal_depths = &variants[0].depths_um;

    println!("SENSITIVITY BAND per synthetic target (envelope of the whole sweep, um)");
    println!(
        "  {:>9} {:>13} {:>12} {:>12} {:>13} {:>10}",
        "known um", "nominal um", "band min", "band max", "band width", "width/dep"
    );
    println!(
        "  {:>9} {:>13} {:>12} {:>12} {:>13} {:>10}",
        "", "", "um", "um", "um", "%"
    );
    for (i, &z) in TARGETS_UM.iter().enumerate() {
        println!(
            "  {:>9.1} {:>13.2} {:>+12.2} {:>+12.2} {:>13.2} {:>10.2}",
            z,
            nominal_depths[i],
            band_min[i],
            band_max[i],
            band_max[i] - band_min[i],
            100.0 * (band_max[i] - band_min[i]) / z
        );
    }
    println!();

    // ---- which axis dominates --------------------------------------------
    let axes = [
        AXIS_KGRID,
        AXIS_DETECTOR,
        AXIS_SOURCE,
        AXIS_INDEX,
        AXIS_CALIBRATION,
    ];
    let mut axis_worst: Vec<(&str, f64)> = axes
        .iter()
        .map(|&a| {
            let w = variants
                .iter()
                .filter(|v| v.sensor.axis == a)
                .map(Variant::worst_abs_shift)
                .fold(0.0, f64::max);
            (a, w)
        })
        .collect();
    axis_worst.sort_by(|a, b| b.1.total_cmp(&a.1));

    println!("BAND BY AXIS (worst |depth shift| over the six targets, um)");
    for (a, w) in &axis_worst {
        println!(
            "  {:<30} {:>9.2}  = {:>6.2} depth bins",
            a,
            w,
            w / depth_bin_um
        );
    }
    let (top_axis, top_shift) = axis_worst[0];
    let noise_worst = axis_worst
        .iter()
        .filter(|(a, _)| *a == AXIS_DETECTOR || *a == AXIS_SOURCE)
        .map(|(_, w)| *w)
        .fold(0.0, f64::max);
    let last = TARGETS_UM.len() - 1;
    println!();
    println!("SENSITIVITY BAND (the reading)");
    println!(
        "  worst |depth shift| over the whole sweep : {worst_overall:.2} um \
         = {:.2} depth bins",
        worst_overall / depth_bin_um
    );
    println!(
        "  deepest target {:.0} um                    : {:+.2} .. {:+.2} um, \
         i.e. {:+.2}% .. {:+.2}% of the known depth",
        TARGETS_UM[last],
        band_min[last],
        band_max[last],
        100.0 * band_min[last] / TARGETS_UM[last],
        100.0 * band_max[last] / TARGETS_UM[last]
    );
    println!(
        "  half width at the deepest target        : {:.2} um = {:.2}x the processing-chain \
         band ({half_bin_um:.2} um)",
        0.5 * (band_max[last] - band_min[last]),
        0.5 * (band_max[last] - band_min[last]) / half_bin_um
    );
    println!("  dominant axis                            : {top_axis} ({top_shift:.2} um)");
    println!(
        "  both noise axes together                 : {noise_worst:.3} um = {:.3} depth bins \
         (noise scatters a peak, it does not bias it)",
        noise_worst / depth_bin_um
    );
    println!();
    println!("  The band is dominated by the axes that scale the depth axis: a wrong");
    println!("  refractive index, a misaligned k-grid and a biased depth calibration all");
    println!("  multiply the depth by (1 + epsilon), so the shift grows with depth. Detector");
    println!("  and source noise only add scatter around the recovered value; at these levels");
    println!("  they move the mean by far less than one depth bin.");
    println!();
    println!("  This is a DIAGNOSTIC OF LABELLED MODEL CHOICES. It is not calibration: no");
    println!("  measured k-grid, no measured A-scan, no reference artefact and no cross-section");
    println!("  was used, and no label here was fitted to anything. It is not measurement");
    println!("  uncertainty: the band is the envelope this model produces when its own labels");
    println!("  are moved by stated amounts, it carries no probability and it is not a coverage");
    println!("  claim about any instrument. NOT CALIBRATED. No hardware validation exists for");
    println!("  anything on this page. No predicted weld penetration: the targets are numbers");
    println!("  typed into a constant, not weld pools.");

    // ---- self-checks -------------------------------------------------------
    let nominal_variant = &variants[0];
    assert!(
        nominal_variant.worst_abs_shift() <= half_bin_um + 1e-6,
        "sensitivity sweep failed: the nominal labels no longer recover the targets \
         (worst shift {:.3} um, half depth bin {half_bin_um:.3} um)",
        nominal_variant.worst_abs_shift()
    );
    assert!(
        noise_worst <= half_bin_um,
        "sensitivity sweep failed: a noise axis biased the depth by {noise_worst:.3} um, \
         more than half a depth bin"
    );
    assert!(
        worst_overall > half_bin_um,
        "sensitivity sweep failed: the labelled assumptions move the depth by only \
         {worst_overall:.3} um, i.e. the sweep is not exercising anything"
    );
    println!();
    println!("SELF-CHECK PASS: nominal labels recover every target, the noise axes stay sub-bin,");
    println!("and the swept labels move the depth outside the processing-chain band.");
    println!(
        "Synthetic / not calibrated / not measurement uncertainty / no predicted weld penetration."
    );
}

// ---------------------------------------------------------------------------
// Tests: the sweep's own invariants, run by `cargo test -p core --examples`.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    /// Fewer realisations than the report: the invariants do not need them.
    const TEST_SEEDS: u64 = 4;

    fn run(sensor: Sensor) -> Variant {
        Variant::run(&Bench::build(), sensor, &TARGETS_UM, TEST_SEEDS)
    }

    fn variant(axis: &'static str, set: impl FnOnce(&mut Sensor)) -> Variant {
        run(Sensor::variant(axis, "test".to_string(), set))
    }

    #[test]
    fn the_nominal_labels_recover_every_target_inside_half_a_depth_bin() {
        let v = run(Sensor::nominal());
        let half_bin = 0.5 * Sensor::nominal().depth_bin_um();
        for (i, &z) in TARGETS_UM.iter().enumerate() {
            assert!(
                v.shifts_um[i].abs() <= half_bin,
                "nominal labels: {z} um recovered with a {:.3} um shift, half bin {half_bin:.3} um",
                v.shifts_um[i]
            );
        }
    }

    #[test]
    fn a_wrong_refractive_index_is_a_depth_scale_error_that_grows_with_depth() {
        // The written index is moved, the assumed one is not, so the label no
        // longer cancels: the recovered depth scales by n_true / n_assumed.
        let low = variant(AXIS_INDEX, |s| s.n_true = 1.44);
        let high = variant(AXIS_INDEX, |s| s.n_true = 1.56);
        let mut prev_low = 0.0f64;
        let mut prev_high = 0.0f64;
        for (i, &z) in TARGETS_UM.iter().enumerate() {
            let expect = z * (1.44 / GROUP_INDEX - 1.0);
            assert!(
                (low.shifts_um[i] - expect).abs() < 1.0,
                "n = 1.44 at {z} um: shift {:.2} um, expected ~{expect:.2} um",
                low.shifts_um[i]
            );
            assert!(low.shifts_um[i] < 0.0 && high.shifts_um[i] > 0.0);
            // A scale error grows with depth; the deepest target moves the most.
            assert!(low.shifts_um[i].abs() >= prev_low.abs());
            assert!(high.shifts_um[i] >= prev_high);
            prev_low = low.shifts_um[i];
            prev_high = high.shifts_um[i];
        }
        // 4 % of index error is 4 % of depth: 80 um at the 2000 um target, i.e.
        // far outside the processing-chain band of half a depth bin.
        assert!(low.worst_abs_shift() > 2.0 * 0.5 * Sensor::nominal().depth_bin_um());
    }

    #[test]
    fn a_misaligned_k_grid_is_a_depth_scale_error() {
        // The k-grid believes a 2 % narrower pixel->wavelength span, so its
        // depth bin is 2 % too coarse and every recovered depth reads ~2 % deep.
        let narrow = variant(AXIS_KGRID, |s| {
            s.grid_lambda_max_nm = LAMBDA0_NM + (LAMBDA_MAX_NM - LAMBDA0_NM) * 0.98;
            s.grid_lambda_min_nm = LAMBDA0_NM - (LAMBDA0_NM - LAMBDA_MIN_NM) * 0.98;
        });
        let wide = variant(AXIS_KGRID, |s| {
            s.grid_lambda_max_nm = LAMBDA0_NM + (LAMBDA_MAX_NM - LAMBDA0_NM) * 1.02;
            s.grid_lambda_min_nm = LAMBDA0_NM - (LAMBDA0_NM - LAMBDA_MIN_NM) * 1.02;
        });
        let mut prev = 0.0f64;
        for (i, &z) in TARGETS_UM.iter().enumerate() {
            assert!(
                (narrow.shifts_um[i] - 0.02 * z).abs() < 0.01 * z,
                "k-grid -2% at {z} um: shift {:.2} um, expected ~{:.2} um",
                narrow.shifts_um[i],
                0.02 * z
            );
            assert!(narrow.shifts_um[i] > 0.0 && wide.shifts_um[i] < 0.0);
            assert!(
                narrow.shifts_um[i] > prev,
                "the scale error must grow with depth"
            );
            prev = narrow.shifts_um[i];
        }
        // The misalignment is a scale error, not an offset: the deepest target
        // moves many times further than the shallowest one.
        assert!(narrow.shifts_um[5] > 4.0 * narrow.shifts_um[0]);
    }

    #[test]
    fn a_calibration_bias_is_reproduced_on_every_target() {
        let scale = variant(AXIS_CALIBRATION, |s| s.scale_bias = 1.01);
        let offset = variant(AXIS_CALIBRATION, |s| s.offset_bias_um = 20.0);
        for (i, &z) in TARGETS_UM.iter().enumerate() {
            assert!(
                (scale.shifts_um[i] - 0.01 * z).abs() < 0.5,
                "scale x1.01 at {z} um: shift {:.2} um, expected ~{:.2} um",
                scale.shifts_um[i],
                0.01 * z
            );
            assert!(
                (offset.shifts_um[i] - 20.0).abs() < 0.5,
                "offset +20 um at {z} um: shift {:.2} um",
                offset.shifts_um[i]
            );
        }
        // A multiplicative bias grows with depth, an additive one does not.
        assert!(scale.shifts_um[5] > scale.shifts_um[0] + 10.0);
        assert!((offset.shifts_um[5] - offset.shifts_um[0]).abs() < 1.0);
    }

    #[test]
    fn detector_and_source_noise_scatter_the_peak_but_do_not_bias_it() {
        let quiet = variant(AXIS_DETECTOR, |s| {
            s.read_noise_rel = READ_NOISE_REL * 0.2;
            s.shot_noise_rel = SHOT_NOISE_REL * 0.2;
        });
        let loud = variant(AXIS_DETECTOR, |s| {
            s.read_noise_rel = READ_NOISE_REL * 5.0;
            s.shot_noise_rel = SHOT_NOISE_REL * 5.0;
        });
        let src = variant(AXIS_SOURCE, |s| s.source_noise_rel = 0.03);
        let half_bin = 0.5 * Sensor::nominal().depth_bin_um();
        for v in [&loud, &src] {
            assert!(
                v.worst_abs_shift() <= half_bin,
                "a noise axis biased the depth by {:.3} um (half bin {half_bin:.3} um)",
                v.worst_abs_shift()
            );
        }
        // ... but the noise does cost scatter, and more noise costs more.
        assert!(loud.worst_scatter() > 2.0 * quiet.worst_scatter());
        assert!(
            loud.worst_prominence_db() > 6.0,
            "the peak must stay findable"
        );
    }

    #[test]
    fn the_sweep_is_deterministic() {
        let a = run(Sensor::variant(AXIS_INDEX, "n = 1.56".to_string(), |s| {
            s.n_true = 1.56
        }));
        let b = run(Sensor::variant(AXIS_INDEX, "n = 1.56".to_string(), |s| {
            s.n_true = 1.56
        }));
        assert_eq!(a.shifts_um, b.shifts_um, "the sweep must reproduce itself");
        assert_eq!(a.scatter_um, b.scatter_um);
    }

    #[test]
    fn the_swept_labels_move_the_depth_outside_the_processing_band() {
        // The point of the sweep: the labelled assumptions dominate the band,
        // while the nominal chain reproduces the depth it was given.
        let half_bin = 0.5 * Sensor::nominal().depth_bin_um();
        let worst = sweep()
            .into_iter()
            .map(|s| Variant::run(&Bench::build(), s, &TARGETS_UM, TEST_SEEDS))
            .map(|v| v.worst_abs_shift())
            .fold(0.0, f64::max);
        assert!(
            worst > 10.0 * half_bin,
            "the swept labels move the depth by only {worst:.2} um"
        );
    }
}
