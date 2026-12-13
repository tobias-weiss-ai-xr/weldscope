//! **Virtual OCT bench** — a 100% software bench for the SD-OCT depth chain.
//!
//! ```text
//! cargo run -q -p core --example virtual_oct_bench
//! ```
//!
//! # What this is
//!
//! A **virtual OCT bench**: no hardware, no spectrometer, no camera, no
//! measured k-grid and no measured A-scan. The bench *invents* a spectrometer
//! and a sample arm out of labelled model choices, writes synthetic
//! interferograms for known synthetic depths, pushes them through the real
//! processing chain (`SdOct::with_grid` → reference subtraction → k-resampling
//! → Hann window → real FFT → log-compressed depth profile → `peak_depth`) and
//! reports how far the recovered depth sits from the depth that was put in. It
//! is the cheapest possible answer to *"does the depth chain still extract the
//! depth it is given, how big is the residual, and what does the k-grid buy?"*
//!
//! # Inputs (every one a labelled model choice, none a measured constant)
//!
//! | Input | Value in this bench | Kind |
//! |---|---|---|
//! | k-grid | `N = 2048` pixels spanning 860 → 820 nm, resampled onto `N` **uniform-k** samples; the grid handed to `SdOct::with_grid` is the fractional source index of every uniform-k sample | `assumption` (a synthetic spectrometer) |
//! | source spectrum | Gaussian in wavelength, centre 840 nm, FWHM 20 nm | `assumption` |
//! | sample-arm reflectivity | 0.35 of the source DC | `assumption` |
//! | refractive index | group index 1.5 of the synthetic sample arm | `assumption` — **not** a weld-pool or alloy measurement |
//! | detector noise | Gaussian read noise `σ_read = 1 %` of the mean source level plus shot noise `σ² = α·S` with `α = 0.1 %`, added *independently* to the sample A-scan and to its reference A-scan | `assumption` |
//! | depth bin | **derived, not assumed**: `depth_bin_um = π / (n · Δk · N)`, i.e. fixed by the k-grid and the group index | `derived` |
//! | depth targets | 250, 500, 750, 1000, 1500, 2000 µm — the synthetic depths written into the interferograms | `assumption` (targets, not welds) |
//! | noise seeds | 8 independent noise realisations per target, from a deterministic LCG | `assumption` |
//! | control spectrometer | 900 → 780 nm, FWHM 40 nm, same chain, only to show what k-resampling buys | `assumption` (a control, not a second design) |
//!
//! # What this is not
//!
//! * **Synthetic.** Every A-scan here is generated in-process from the table
//!   above. There is no measured grid and no measured spectrum anywhere in
//!   this file, and no cross-section, no calibration artefact and no weld.
//! * **Not calibrated.** Nothing is compared with a real instrument, so the
//!   residuals below are *processing-chain* residuals of a synthetic bench:
//!   **not** a sensor accuracy, **not** a depth calibration and **not** a
//!   validation. The generator and the extractor share the same group
//!   refractive index, so the index label cancels here; in a real bench it
//!   would be a first-order systematic (see "NOT IN THE BAND").
//! * **No hardware validation.** No camera, no spectrometer, no FPGA, no
//!   bitstream and no acquisition was involved in any number below.
//! * **No predicted weld penetration.** The targets are numbers typed into a
//!   constant, not weld pools. Nothing here says how deep any weld goes.

use core::{SdOct, PAD_LEN, SPEC_BINS};

// ---------------------------------------------------------------------------
// Model inputs — every value below is a labelled model choice (`assumption`),
// not a measured constant, not a datasheet figure and not a calibration.
// ---------------------------------------------------------------------------

/// Native spectrometer pixel count: the repo's reference mesh length.
const N: usize = SPEC_BINS;

/// Wavelength at pixel 0 (longest) and at pixel `N - 1` (shortest), in nm.
/// Wavelength *decreases* with the pixel index, so `k` increases with it.
/// A 40 nm span around an 840 nm source: a synthetic spectrometer, no more.
const LAMBDA_MAX_NM: f64 = 860.0;
const LAMBDA_MIN_NM: f64 = 820.0;

/// Centre wavelength of the synthetic source, in nm.
const LAMBDA0_NM: f64 = 840.0;

/// FWHM bandwidth of the synthetic source, in nm.
const SOURCE_FWHM_NM: f64 = 20.0;

/// Group refractive index of the synthetic sample arm. **A model choice**,
/// not a weld-pool or alloy measurement.
const GROUP_INDEX: f64 = 1.5;

/// Sample-arm reflectivity, as a fraction of the source DC term.
const REFLECTIVITY: f64 = 0.35;

/// Detector read noise, as a fraction of the mean source level.
const READ_NOISE_REL: f64 = 0.01;

/// Shot-noise coefficient: variance added per unit of source amplitude, as a
/// fraction of the mean source level.
const SHOT_NOISE_REL: f64 = 0.001;

/// The known synthetic depths the bench writes into the interferograms, in µm.
const TARGETS_UM: [f64; 6] = [250.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0];

/// Independent noise realisations per target (the bench's scatter estimate).
const NOISE_SEEDS: u64 = 8;

/// Half width of the depth gate the peak is searched in, in depth bins.
const GATE_HALF_WIDTH: usize = 20;

/// Depth bins ignored by the blind search: the reference-subtraction residual
/// and the window skirt live there, no target does.
const DC_GUARD: usize = 8;

/// Control spectrometer: a wider span with a proportionally wider source, used
/// once, noise-free, to show what the explicit k-grid buys. **A control, not a
/// second design proposal.**
const CONTROL_LAMBDA_MAX_NM: f64 = 900.0;
const CONTROL_LAMBDA_MIN_NM: f64 = 780.0;
const CONTROL_LAMBDA0_NM: f64 = 840.0;
const CONTROL_FWHM_NM: f64 = 40.0;

/// Fractions of the unambiguous depth range the control is run at.
const CONTROL_DEPTH_FRACTIONS: [f64; 3] = [0.25, 0.50, 0.75];

const PI: f64 = std::f64::consts::PI;
const LN_2: f64 = std::f64::consts::LN_2;

// ---------------------------------------------------------------------------
// The bench: k-grid, source spectrum and the synthetic A-scan generator
// ---------------------------------------------------------------------------

/// A software-only OCT front end: an explicit k-grid, a source spectrum and a
/// synthetic sample arm.
struct Bench {
    /// Native pixel grid, wavelength in nm, wavelength decreasing with index.
    lambda_nm: Vec<f64>,
    /// `k = 2π/λ` in µm⁻¹ at every native pixel.
    k_per_um: Vec<f64>,
    /// Source envelope on the native pixel grid, normalised to mean 1.
    source: Vec<f64>,
    /// The explicit k-grid handed to `SdOct::with_grid`: for every uniform-k
    /// output sample, the fractional index of the native pixel it comes from.
    grid: Vec<f32>,
    k_min_per_um: f64,
    dk_per_um: f64,
    /// Depth per FFT bin, **derived** from the k-grid and the group index.
    depth_bin_um: f64,
    /// Unambiguous depth range `N/2 · depth_bin_um`, in µm.
    depth_range_um: f64,
    /// Axial resolution of the synthetic source inside the synthetic sample.
    axial_res_um: f64,
    /// Largest deviation of the k-grid from a linear grid, in pixels: the
    /// nonlinearity `SdOct::with_grid` is actually asked to undo.
    grid_skew_px: f64,
}

impl Bench {
    /// Build the bench from a labelled spectrometer and source definition.
    fn with_span(lambda_max_nm: f64, lambda_min_nm: f64, lambda0_nm: f64, fwhm_nm: f64) -> Self {
        let dlam = (lambda_max_nm - lambda_min_nm) / (N as f64 - 1.0);
        let lambda_nm: Vec<f64> = (0..N).map(|i| lambda_max_nm - i as f64 * dlam).collect();
        let k_per_um: Vec<f64> = lambda_nm.iter().map(|l| 2.0 * PI / (*l / 1000.0)).collect();
        let k_min_per_um = k_per_um[0];
        let k_max_per_um = k_per_um[N - 1];
        let dk_per_um = (k_max_per_um - k_min_per_um) / (N as f64 - 1.0);

        // Uniform-k output samples mapped back onto the native pixel grid.
        // This *is* the k-grid: a synthetic stand-in for the fractional source
        // indices a measured spectrometer calibration would supply.
        let grid: Vec<f32> = (0..N)
            .map(|j| {
                let lam_j_nm = 2.0 * PI / (k_min_per_um + j as f64 * dk_per_um) * 1000.0;
                ((lambda_max_nm - lam_j_nm) / dlam).clamp(0.0, (N - 1) as f64) as f32
            })
            .collect();
        let grid_skew_px = (0..N)
            .map(|j| (grid[j] - j as f32).abs() as f64)
            .fold(0.0f64, f64::max);

        // Gaussian source spectrum, normalised so the mean level is 1.0.
        let mut source: Vec<f64> = lambda_nm
            .iter()
            .map(|l| (-4.0 * LN_2 * ((l - lambda0_nm) / fwhm_nm).powi(2)).exp())
            .collect();
        let mean = source.iter().sum::<f64>() / N as f64;
        for s in source.iter_mut() {
            *s /= mean;
        }

        // Derived, not assumed: one FFT bin is π / (n · Δk · N) of depth.
        let depth_bin_um = PI / (GROUP_INDEX * dk_per_um * N as f64);
        // Coherence-gate FWHM of the synthetic source inside the synthetic
        // sample: 2 ln2 · λ0² / (π · n · Δλ). A labelled derived figure.
        let axial_res_um =
            2.0 * LN_2 * (lambda0_nm / 1000.0).powi(2) / (PI * GROUP_INDEX * (fwhm_nm / 1000.0));

        Bench {
            lambda_nm,
            k_per_um,
            source,
            grid,
            k_min_per_um,
            dk_per_um,
            depth_bin_um,
            depth_range_um: depth_bin_um * (N as f64 / 2.0),
            axial_res_um,
            grid_skew_px,
        }
    }

    /// The bench this example reports on.
    fn build() -> Self {
        Self::with_span(LAMBDA_MAX_NM, LAMBDA_MIN_NM, LAMBDA0_NM, SOURCE_FWHM_NM)
    }

    /// Noise-free sample arm: `S(k) = src(k) · (1 + R · cos(2 · n · z · k))`,
    /// i.e. one reflector at `depth_um` seen through the round trip `2 · n · z`.
    fn sample_arm(&self, depth_um: f64) -> Vec<f32> {
        (0..N)
            .map(|i| {
                let phase = 2.0 * GROUP_INDEX * depth_um * self.k_per_um[i];
                (self.source[i] * (1.0 + REFLECTIVITY * phase.cos())) as f32
            })
            .collect()
    }

    /// One synthetic A-scan plus its synthetic reference A-scan.
    ///
    /// Detector noise is added *independently* to the sample A-scan and to the
    /// reference A-scan, because a real background is a second acquisition,
    /// not the same noise subtracted from itself.
    fn synthetic_ascan(&self, depth_um: f64, seed: u64) -> (Vec<f32>, Vec<f32>) {
        let mut rng = Lcg::new(seed);
        let clean = self.sample_arm(depth_um);
        let mut sample = Vec::with_capacity(N);
        let mut reference = Vec::with_capacity(N);
        for i in 0..N {
            let src = self.source[i];
            let c = clean[i] as f64;
            let sigma_sample = (READ_NOISE_REL.powi(2) + SHOT_NOISE_REL * c.max(0.0)).sqrt();
            let sigma_ref = (READ_NOISE_REL.powi(2) + SHOT_NOISE_REL * src.max(0.0)).sqrt();
            sample.push((c + sigma_sample * rng.gauss()) as f32);
            reference.push((src + sigma_ref * rng.gauss()) as f32);
        }
        (sample, reference)
    }
}

// ---------------------------------------------------------------------------
// Deterministic noise: a tiny LCG + Box-Muller, so the bench needs no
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
// Peak search helpers
// ---------------------------------------------------------------------------

/// Gate window `[gmin, gmax)` around an expected depth, in bins.
fn gate(depth_bin_um: f64, depth_um: f64, depth_bins: usize) -> (usize, usize) {
    let expected = depth_um / depth_bin_um;
    let gmin = (expected as usize)
        .saturating_sub(GATE_HALF_WIDTH)
        .max(DC_GUARD);
    let gmax = ((expected as usize) + GATE_HALF_WIDTH).min(depth_bins);
    (gmin, gmax)
}

/// Peak level above the profile's median floor, in dB.
///
/// The floor is the median of the profile outside the gate, so a target peak
/// never inflates it; it is the level the residual reference subtraction and
/// the detector noise put down.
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

/// What one synthetic A-scan produced.
struct Measurement {
    /// Peak bin from the gated search (the bench knows where it put the target).
    gated_bin: f64,
    /// Peak bin from a blind search over the whole profile: an independent
    /// check that nothing — residual DC, window skirt, noise — beats the target.
    blind_bin: Option<f64>,
    /// Peak level above the profile's median floor, in dB.
    prominence_db: f64,
}

fn measure(bench: &Bench, depth_um: f64, seed: u64) -> Measurement {
    let (sample, reference) = bench.synthetic_ascan(depth_um, seed);
    // The explicit k-grid goes in here, together with the synthetic reference
    // A-scan that `process` subtracts as its background.
    let mut oct = SdOct::with_grid(N, PAD_LEN, reference, bench.grid.clone());
    let mut profile = vec![0.0; oct.depth_bins];
    oct.process(&sample, &mut profile);

    let (gmin, gmax) = gate(bench.depth_bin_um, depth_um, oct.depth_bins);
    let gated_bin = oct
        .peak_depth(&profile, gmin, gmax)
        .unwrap_or_else(|| panic!("no peak in the gate [{gmin}, {gmax}) for depth {depth_um} um"))
        as f64;

    let blind_bin = oct
        .peak_depth(&profile, DC_GUARD, oct.depth_bins)
        .map(f64::from);

    Measurement {
        gated_bin,
        blind_bin,
        prominence_db: prominence_db(&profile, gmin, gmax),
    }
}

/// Noise-free residual of one depth, with and without k-resampling.
///
/// The control that answers *"what does the explicit k-grid buy?"*: the same
/// synthetic sample arm and the same chain, once through `SdOct::with_grid`
/// and once through `SdOct::new`'s identity grid (i.e. pretending the native
/// pixels are already uniform in `k`).
fn control_residuals(bench: &Bench, depth_um: f64) -> (f64, f64) {
    let sample = bench.sample_arm(depth_um);
    let reference: Vec<f32> = bench.source.iter().map(|s| *s as f32).collect();
    let (gmin, gmax) = gate(bench.depth_bin_um, depth_um, N / 2);
    let expected = depth_um / bench.depth_bin_um;

    let mut with_grid = SdOct::with_grid(N, PAD_LEN, reference.clone(), bench.grid.clone());
    let mut profile = vec![0.0; with_grid.depth_bins];
    with_grid.process(&sample, &mut profile);
    let res_grid = (with_grid
        .peak_depth(&profile, gmin, gmax)
        .expect("peak with k-grid") as f64
        - expected)
        * bench.depth_bin_um;

    let mut identity = SdOct::new(N, PAD_LEN, reference);
    let mut profile = vec![0.0; identity.depth_bins];
    identity.process(&sample, &mut profile);
    let res_identity = (identity
        .peak_depth(&profile, gmin, gmax)
        .expect("peak with identity grid") as f64
        - expected)
        * bench.depth_bin_um;

    (res_grid, res_identity)
}

fn main() {
    let bench = Bench::build();

    println!("WeldScope virtual OCT bench — software only, no hardware, not calibrated");
    println!();
    println!("INPUTS (labelled model choices, none a measured constant)");
    println!(
        "  spectrometer : {N} pixels, {LAMBDA_MAX_NM} -> {LAMBDA_MIN_NM} nm, pixel pitch {:.5} nm \
         (wavelength decreasing with pixel index)",
        bench.lambda_nm[0] - bench.lambda_nm[1]
    );
    println!(
        "  k-grid       : {:.6} -> {:.6} 1/um, dk = {:.9} 1/um, resampled to {N} uniform-k samples",
        bench.k_min_per_um,
        bench.k_min_per_um + (N as f64 - 1.0) * bench.dk_per_um,
        bench.dk_per_um
    );
    println!(
        "  k-grid skew  : {:.2} pixels away from a linear grid (what with_grid undoes)",
        bench.grid_skew_px
    );
    println!(
        "  source       : Gaussian, centre {LAMBDA0_NM} nm, FWHM {SOURCE_FWHM_NM} nm \
         -> axial resolution {:.2} um in the sample",
        bench.axial_res_um
    );
    println!("  reflectivity : {REFLECTIVITY} of the source DC (synthetic sample arm)");
    println!(
        "  refractive   : group index {GROUP_INDEX} of the synthetic sample arm \
         (model choice, not a weld-pool value)"
    );
    println!(
        "  noise        : detector read noise sigma = {:.2}% of the mean source level \
         + shot noise sigma^2 = {:.2}% * S",
        100.0 * READ_NOISE_REL,
        100.0 * SHOT_NOISE_REL
    );
    println!(
        "  noise        : added independently to the sample A-scan and to its reference A-scan"
    );
    println!(
        "  depth bin    : {:.4} um/bin, derived as pi / (n * dk * N) from the k-grid \
         and the refractive index",
        bench.depth_bin_um
    );
    println!(
        "  depth range  : {:.2} mm ({N} uniform-k samples, {} depth bins, {PAD_LEN} zero-pad)",
        bench.depth_range_um / 1000.0,
        N / 2
    );
    println!();

    println!("SYNTHETIC A-SCANS through SdOct::with_grid -> process -> peak_depth");
    println!(
        "  per target: {NOISE_SEEDS} independent noise realisations, \
         +/-{GATE_HALF_WIDTH}-bin gate, blind search over bins {DC_GUARD}..{}",
        N / 2
    );
    println!();
    println!(
        "  {:>9} {:>10} {:>12} {:>10} {:>10} {:>9} {:>7} {:>4} {:>7} {:>7}",
        "known um",
        "known bin",
        "measured um",
        "residual",
        "scatter",
        "u_total",
        "|r|/u",
        "band",
        "blind",
        "promin."
    );
    println!(
        "  {:>9} {:>10} {:>12} {:>10} {:>10} {:>9} {:>7} {:>4} {:>7} {:>7}",
        "", "", "", "um", "um", "um", "", "", "agree", "dB"
    );

    let half_bin_um = 0.5 * bench.depth_bin_um;
    let mut worst_residual = 0.0f64;
    let mut worst_ratio = 0.0f64;
    let mut worst_scatter = 0.0f64;
    let mut rows: Vec<String> = Vec::new();

    for (ti, &depth_um) in TARGETS_UM.iter().enumerate() {
        let mut bins = Vec::with_capacity(NOISE_SEEDS as usize);
        let mut blind_ok = 0usize;
        let mut prominence = 0.0f64;
        for s in 0..NOISE_SEEDS {
            let m = measure(&bench, depth_um, 1000 + 97 * (ti as u64 * NOISE_SEEDS + s));
            bins.push(m.gated_bin);
            prominence += m.prominence_db;
            let expected_bin = depth_um / bench.depth_bin_um;
            if let Some(b) = m.blind_bin {
                if (b - expected_bin).abs() <= GATE_HALF_WIDTH as f64 {
                    blind_ok += 1;
                }
            }
        }
        prominence /= NOISE_SEEDS as f64;

        let mean_bin = bins.iter().sum::<f64>() / bins.len() as f64;
        let var =
            bins.iter().map(|b| (b - mean_bin).powi(2)).sum::<f64>() / (bins.len() - 1) as f64;
        let scatter_um = var.sqrt() * bench.depth_bin_um;
        let measured_um = mean_bin * bench.depth_bin_um;
        let residual_um = measured_um - depth_um;
        // Uncertainty of the recovered depth: half a depth bin (the quantisation
        // the peak picker cannot resolve) in quadrature with the scatter over
        // independent noise realisations. **A synthetic self-check band, not a
        // measurement uncertainty of any sensor.**
        let u_total_um = (half_bin_um.powi(2) + scatter_um.powi(2)).sqrt();
        let ratio = residual_um.abs() / u_total_um;
        let in_band = ratio <= 1.0;
        let blind_frac = blind_ok as f64 / NOISE_SEEDS as f64;

        worst_residual = worst_residual.max(residual_um.abs());
        worst_ratio = worst_ratio.max(ratio);
        worst_scatter = worst_scatter.max(scatter_um);

        rows.push(format!(
            "  {:>9.1} {:>10.3} {:>12.2} {:>+10.3} {:>10.3} {:>9.3} {:>7.2} {:>4} {:>6.0}% {:>7.1}",
            depth_um,
            depth_um / bench.depth_bin_um,
            measured_um,
            residual_um,
            scatter_um,
            u_total_um,
            ratio,
            if in_band { "yes" } else { "OUT" },
            100.0 * blind_frac,
            prominence
        ));
    }
    for r in &rows {
        println!("{r}");
    }
    println!();

    println!("CONTROL: what the explicit k-grid buys (noise-free, same chain, no other change)");
    println!("  the identity grid is SdOct::new's default: it pretends the native pixels are uniform in k");
    let control = Bench::with_span(
        CONTROL_LAMBDA_MAX_NM,
        CONTROL_LAMBDA_MIN_NM,
        CONTROL_LAMBDA0_NM,
        CONTROL_FWHM_NM,
    );
    println!(
        "  {:>12} {:>9} {:>10} {:>12} {:>13} {:>12}",
        "spectrometer", "skew px", "depth um", "depth bin", "k-grid resid", "identity resid"
    );
    let mut control_rows: Vec<String> = Vec::new();
    for (label, b) in [
        (format!("{LAMBDA_MAX_NM}-{LAMBDA_MIN_NM} nm"), &bench),
        (
            format!("{CONTROL_LAMBDA_MAX_NM}-{CONTROL_LAMBDA_MIN_NM} nm"),
            &control,
        ),
    ] {
        for &frac in CONTROL_DEPTH_FRACTIONS.iter() {
            let depth_um = frac * b.depth_range_um;
            let (res_grid, res_identity) = control_residuals(b, depth_um);
            control_rows.push(format!(
                "  {:>12} {:>9.1} {:>10.0} {:>12.3} {:>+13.3} {:>+12.3}",
                label, b.grid_skew_px, depth_um, b.depth_bin_um, res_grid, res_identity
            ));
        }
    }
    for r in &control_rows {
        println!("{r}");
    }
    println!(
        "  (residuals in um, noise-free with an exact reference: the identity grid turns the k"
    );
    println!("   nonlinearity into a depth *scale* error, which stays under the peak picker's");
    println!("   quantisation at shallow depth on the narrow span and reaches whole depth bins");
    println!("   on the wider span; the explicit k-grid stays orders of magnitude below it)");
    println!();

    println!("READING (synthetic self-check, not calibrated, no hardware validation)");
    println!(
        "  worst |residual|      : {:.3} um = {:.3} depth bin over {} synthetic depths",
        worst_residual,
        worst_residual / bench.depth_bin_um,
        TARGETS_UM.len()
    );
    println!("  worst residual / band : {worst_ratio:.2} (must be <= 1.00)");
    println!(
        "  worst noise scatter   : {:.3} um = {:.3} depth bin",
        worst_scatter,
        worst_scatter / bench.depth_bin_um
    );
    println!(
        "  band                  : sqrt((half depth bin)^2 + scatter^2), half depth bin = {half_bin_um:.3} um"
    );
    println!();
    println!("  The residual is a *processing-chain* residual of a synthetic bench: the peak");
    println!("  picker's sub-bin bias plus detector-noise scatter. The band is half a depth");
    println!("  bin — the quantisation the peak picker cannot resolve — and is deliberately");
    println!("  conservative: it is many times the worst residual measured above.");
    println!();
    println!("NOT IN THE BAND (labelled systematics the synthetic bench cannot see)");
    println!(
        "  group refractive index : the generator and the extractor share {GROUP_INDEX}, so a wrong"
    );
    println!(
        "                          index cancels here. In a real bench a 1% index error would"
    );
    println!(
        "                          move the 2000 um target by {:.1} um, i.e. {:.1}x the band.",
        0.01 * 2000.0,
        0.01 * 2000.0 / half_bin_um
    );
    println!("  k-grid / pixel wavelengths: assumed exact; a real spectrometer calibration");
    println!("                          carries its own curve, fit and drift.");
    println!(
        "  source bandwidth / dispersion: assumed exact and non-dispersive; a real source has"
    );
    println!("                          a shape, and a real sample arm disperses.");
    println!();
    println!("NOT CALIBRATED. No measured k-grid, no measured A-scan, no cross-section and no");
    println!("reference artefact was used. No hardware validation exists for anything on this");
    println!("page. Every depth above is a synthetic target typed into a constant, so this bench");
    println!("makes no accuracy claim for any instrument and gives no predicted weld penetration.");

    // ---- self-checks: the bench must recover what it wrote ----
    assert!(
        worst_ratio <= 1.0,
        "virtual bench failed: worst residual {worst_residual:.3} um exceeds its band \
         (ratio {worst_ratio:.2})"
    );
    assert!(
        worst_scatter <= half_bin_um,
        "virtual bench failed: noise scatter {worst_scatter:.3} um is not sub-bin"
    );
    println!();
    println!("SELF-CHECK PASS: every synthetic depth recovered inside its stated band.");
    println!(
        "Synthetic / not calibrated / no hardware validation / no predicted weld penetration."
    );
}

// ---------------------------------------------------------------------------
// Tests: the bench's own invariants, run by `cargo test -p core --examples`.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k_grid_is_monotonic_and_spans_the_pixel_grid() {
        let b = Bench::build();
        assert_eq!(b.grid.len(), N);
        assert!(
            (b.grid[0] - 0.0).abs() < 1e-3,
            "first uniform-k sample is pixel 0"
        );
        assert!(
            (b.grid[N - 1] - (N - 1) as f32).abs() < 1e-3,
            "last sample is the last pixel"
        );
        for j in 1..N {
            assert!(
                b.grid[j] >= b.grid[j - 1],
                "k-grid must not fold back at {j}"
            );
        }
        assert!(
            b.grid_skew_px > 1.0,
            "the grid should be nonlinear, skew {}",
            b.grid_skew_px
        );
        assert!(b.grid.iter().all(|g| *g >= 0.0 && *g <= (N - 1) as f32));
    }

    #[test]
    fn depth_bin_follows_from_the_k_grid_and_the_refractive_index() {
        let b = Bench::build();
        let expect = PI / (GROUP_INDEX * b.dk_per_um * N as f64);
        assert!((b.depth_bin_um - expect).abs() < 1e-9);
        // A larger group index compresses the depth scale.
        let compressed = PI / ((GROUP_INDEX + 0.1) * b.dk_per_um * N as f64);
        assert!(compressed < b.depth_bin_um);
        // A wider k span (the control spectrometer) makes the bin finer.
        let control = Bench::with_span(
            CONTROL_LAMBDA_MAX_NM,
            CONTROL_LAMBDA_MIN_NM,
            CONTROL_LAMBDA0_NM,
            CONTROL_FWHM_NM,
        );
        assert!(control.dk_per_um > b.dk_per_um);
        assert!(control.depth_bin_um < b.depth_bin_um);
        // Every target must lie inside the unambiguous depth range.
        for &z in TARGETS_UM.iter() {
            assert!(
                z / b.depth_bin_um < N as f64 / 2.0 - GATE_HALF_WIDTH as f64,
                "{z} um out of range"
            );
        }
    }

    #[test]
    fn noise_is_deterministic_per_seed_and_changes_with_the_seed() {
        let b = Bench::build();
        let (a1, r1) = b.synthetic_ascan(500.0, 42);
        let (a2, r2) = b.synthetic_ascan(500.0, 42);
        assert_eq!(a1, a2, "same seed must reproduce the synthetic A-scan");
        assert_eq!(r1, r2, "same seed must reproduce the reference A-scan");
        let (a3, _) = b.synthetic_ascan(500.0, 43);
        assert_ne!(a1, a3, "a new seed must give a new noise realisation");
        // The noise must be a perturbation, not the signal.
        let clean = b.sample_arm(500.0);
        let dev: f64 = (0..N)
            .map(|i| (a1[i] - clean[i]) as f64)
            .map(|d| d * d)
            .sum();
        let power: f64 = clean.iter().map(|v| *v as f64).map(|v| v * v).sum();
        assert!(dev / power < 0.05, "noise power ratio {}", dev / power);
    }

    #[test]
    fn every_target_is_recovered_and_the_blind_search_agrees() {
        let b = Bench::build();
        for &z in TARGETS_UM.iter() {
            let m = measure(&b, z, 1000);
            let expected = z / b.depth_bin_um;
            let residual_um = (m.gated_bin - expected) * b.depth_bin_um;
            assert!(
                residual_um.abs() <= 0.5 * b.depth_bin_um + 1e-6,
                "target {z} um: residual {residual_um:.3} um exceeds half a depth bin"
            );
            let blind = m.blind_bin.expect("blind search must find a peak");
            assert!(
                (blind - expected).abs() <= GATE_HALF_WIDTH as f64,
                "target {z} um: blind peak at bin {blind}, expected {expected}"
            );
            assert!(
                m.prominence_db > 6.0,
                "target {z} um: peak prominence {:.1} dB is too low",
                m.prominence_db
            );
        }
    }

    #[test]
    fn the_explicit_k_grid_beats_the_identity_grid() {
        // On the bench's own narrow span the identity grid is already off by a
        // few tenths of a micron; on the wider control span it is off by whole
        // depth bins, while the explicit k-grid stays inside half a bin.
        let bench = Bench::build();
        let control = Bench::with_span(
            CONTROL_LAMBDA_MAX_NM,
            CONTROL_LAMBDA_MIN_NM,
            CONTROL_LAMBDA0_NM,
            CONTROL_FWHM_NM,
        );
        for (b, max_grid_res) in [(&bench, 0.5), (&control, 0.5)] {
            for &frac in CONTROL_DEPTH_FRACTIONS.iter() {
                let (res_grid, res_identity) = control_residuals(b, frac * b.depth_range_um);
                assert!(
                    res_grid.abs() <= max_grid_res * b.depth_bin_um,
                    "k-grid residual {res_grid:.3} um at {} um",
                    frac * b.depth_range_um
                );
                assert!(
                    res_identity.abs() > res_grid.abs(),
                    "identity grid residual {res_identity:.3} um should be the larger one"
                );
            }
        }
        let (_, res_identity) = control_residuals(&control, 0.75 * control.depth_range_um);
        assert!(
            res_identity.abs() > control.depth_bin_um,
            "the control span should show the identity grid off by more than one depth bin, \
             got {res_identity:.3} um"
        );
    }
}
