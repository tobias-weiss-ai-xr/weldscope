#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(seed: u64) -> SimConfig {
        SimConfig {
            seed, noise_amp: 0.0, dc_level: 0.0, peak_amp: 100.0,
            peak_width_bins: 4.0, depth0_bins: 300.0, osc_amp_bins: 10.0,
            osc_hz: 100.0, defects: vec![], physics: None,
        }
    }

    #[test]
    fn depth_stays_in_bounds() {
        let mut m = KeyholeModel::new(cfg(7));
        for _ in 0..1000 { m.advance(); }
        let d = m.depth();
        assert!(d > 1.0 && d < 2048.0 * 0.45, "depth {d}");
    }

    #[test]
    fn incomplete_defect_ramps_depth_down() {
        let mut c = cfg(7);
        // window sized to the 5000-sample walk (5000/80_000 s) so p reaches 1.0
        c.defects = vec![(0.0, 5000.0 / 80_000.0, Defect::Incomplete)];
        let mut m = KeyholeModel::new(c);
        m.advance();
        let mut lo = m.depth();
        for _ in 0..5000 { lo = lo.min(m.depth()); m.advance(); }
        assert!(lo < 200.0, "incomplete should drop depth, min={lo}");
    }

    #[test]
    fn spectrum_is_deterministic_for_seed() {
        let a = { let mut m = KeyholeModel::new(cfg(7)); m.advance() };
        let b = { let mut m = KeyholeModel::new(cfg(7)); m.advance() };
        assert_eq!(a, b);
        assert!(a.iter().any(|&v| v != 0.0));
    }

    // ---- property/invariant tests (8 seeds x every defect kind) ----

    const FRAMES: usize = 4096;
    const DT: f64 = 1.0 / 80_000.0; // mirrors KeyholeModel::dt
    const DEFECT_WINDOW: (f64, f64) = (0.008, 0.024);

    /// Depth trace over FRAMES frames, driving time directly: depth() depends
    /// only on t (and hash01(frame)), not on advance()'s spectrum FFT, so this
    /// exercises the identical depth trace at negligible cost.
    fn trace(seed: u64, defects: &[(f64, f64, Defect)]) -> Vec<f32> {
        let mut c = cfg(seed);
        c.defects = defects.to_vec();
        let mut m = KeyholeModel::new(c);
        (0..FRAMES)
            .map(|f| {
                m.t = f as f64 * DT;
                m.depth()
            })
            .collect()
    }

    #[test]
    fn keyhole_invariants_across_seeds_and_defects() {
        let w0 = (DEFECT_WINDOW.0 / DT) as usize;
        let w1 = (DEFECT_WINDOW.1 / DT) as usize;
        let kinds = [
            Defect::None,
            Defect::Spatter,
            Defect::Pore,
            Defect::Incomplete,
            Defect::Humping,
        ];
        for seed in 0..8u64 {
            let base = trace(seed, &[]);
            for kind in kinds {
                let tr = trace(seed, &[(DEFECT_WINDOW.0, DEFECT_WINDOW.1, kind)]);
                for &d in &tr {
                    assert!(d.is_finite(), "seed {seed} {kind:?}: non-finite depth {d}");
                    // documented valid range: depth() clamps to
                    // [1.0, SPEC_BINS * 0.45]
                    assert!(
                        (1.0..=SPEC_BINS as f32 * 0.45).contains(&d),
                        "seed {seed} {kind:?}: depth {d} outside [1, SPEC_BINS*0.45]"
                    );
                }
                // window mean/std vs the defect-free baseline at the same frames
                let n = (w1 - w0) as f32;
                let stats = |t: &[f32]| {
                    let (mut s, mut s2) = (0.0f32, 0.0f32);
                    for &v in &t[w0..w1] {
                        s += v;
                        s2 += v * v;
                    }
                    let mean = s / n;
                    (mean, (s2 / n - mean * mean).max(0.0).sqrt())
                };
                let (mean, std) = stats(&tr);
                let (bmean, bstd) = stats(&base);
                match kind {
                    Defect::None => {
                        let maxd = tr
                            .iter()
                            .zip(&base)
                            .map(|(a, b)| (a - b).abs())
                            .fold(0.0f32, f32::max);
                        assert!(maxd < 1e-6, "seed {seed}: None deviates by {maxd}");
                    }
                    // Spatter adds zero-mean +-30-bin jitter, so its signature
                    // is variability, not mean (prose said "up"; adapted to the
                    // model's real invariant). Humping is a +-20-bin oscillation:
                    // same std-up signature. Both exceed the ~7-bin baseline std
                    // several-fold, so the per-seed sign is noise-robust.
                    Defect::Spatter | Defect::Humping => {
                        assert!(
                            std > bstd,
                            "seed {seed} {kind:?}: window std {std} not above baseline {bstd}"
                        );
                    }
                    // Pore multiplies z by ~0.825 on average, Incomplete ramps
                    // 0.80 -> 0.35: both must pull the window mean down.
                    Defect::Pore | Defect::Incomplete => {
                        assert!(
                            mean < bmean,
                            "seed {seed} {kind:?}: window mean {mean} not below baseline {bmean}"
                        );
                    }
                }
            }
        }
    }
}

use num_complex::Complex32;
use rand::distributions::Distribution;
use rand::rngs::StdRng;
use rand::SeedableRng;
use rand_distr::Normal;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};

mod actuator;
mod joint;
mod plant;
mod sources;

pub use actuator::{Actuator, MAX_ADJUST};
pub use joint::{Joint, DEFAULT_BOTTOM_PENETRATION_PCT, JOINTS_DIR};
pub use plant::{PlantConstants, AMBIENT_C};
pub use sources::{LedgerEntry, Sources, EMBEDDED, LEDGER_PATH};

pub const SPEC_BINS: usize = 2048;

/// A-scan rate of the legacy time base (`1 / 80_000` s per A-scan), used by
/// every recipe without a `physics` block.
pub const LEGACY_ASCAN_RATE_HZ: f32 = 80_000.0;

/// Optional physical units of the sensor a recipe emulates (`physics` block).
///
/// The model itself works in bins and frames; this block is the only place
/// where micrometres, milliseconds and an A-scan rate exist. `ascan_rate_hz`
/// drives the time base (`KeyholeModel` steps `1 / ascan_rate_hz` s per
/// A-scan) and `depth_bin_um` scales `depth()` to micrometres.
///
/// Every number attributed to a datasheet or a paper names its source in
/// `source`. The three datasheet figures may be omitted (or left at `0`)
/// when the cited source does not state them; the preset's `name` then says
/// so. No figure is interpolated or invented.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Physics {
    /// What the sensor is, including what the source does not state.
    pub name: String,
    /// Provenance of the figures: vendor URL or DOI.
    pub source: String,
    /// A-scans per second; the model's time step is `1 / ascan_rate_hz`.
    pub ascan_rate_hz: f32,
    /// Axial resolution in µm; `0` when the source does not state it.
    #[serde(default)]
    pub axial_resolution_um: f32,
    /// Measuring depth range `[min, max]` in mm; `[0, 0]` when not stated.
    #[serde(default)]
    pub depth_range_mm: [f32; 2],
    /// Light-source wavelength range `[min, max]` in nm; `[0, 0]` when not stated.
    #[serde(default)]
    pub wavelength_nm: [f32; 2],
    /// Micrometres per depth bin: `depth_um = depth_bins * depth_bin_um`.
    pub depth_bin_um: f32,
}

impl Physics {
    /// Depth in micrometres for a depth measured in bins.
    pub fn depth_um(&self, bins: f32) -> f32 {
        bins * self.depth_bin_um
    }

    /// Simulated time in seconds of A-scan number `frame` (0-based).
    pub fn time_s(&self, frame: usize) -> f32 {
        frame as f32 / self.ascan_rate_hz
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Defect {
    None,
    Spatter,
    Pore,
    Incomplete,
    Humping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimConfig {
    pub seed: u64,
    pub noise_amp: f32,        // additive gaussian noise on the spectrum
    pub dc_level: f32,         // DC pedestal
    pub peak_amp: f32,         // keyhole reflection amplitude
    pub peak_width_bins: f32,  // keyhole peak width in depth bins
    pub depth0_bins: f32,      // nominal keyhole depth (bins)
    pub osc_amp_bins: f32,     // keyhole oscillation amplitude
    pub osc_hz: f64,           // keyhole oscillation frequency
    pub defects: Vec<(f64, f64, Defect)>, // (start_s, end_s, kind)
    /// Physical units of the sensor; `None` = legacy behaviour (bins, 80 kHz).
    #[serde(default)]
    pub physics: Option<Physics>,
}

/// A-scan rate that drives a recipe's time base: `physics.ascan_rate_hz` when
/// it is a usable rate, otherwise the legacy 80 kHz.
fn ascan_rate_hz_of(cfg: &SimConfig) -> f64 {
    cfg.physics
        .as_ref()
        .map(|p| p.ascan_rate_hz)
        .filter(|r| r.is_finite() && *r > 0.0)
        .map(f64::from)
        .unwrap_or(f64::from(LEGACY_ASCAN_RATE_HZ))
}

pub struct KeyholeModel {
    cfg: SimConfig,
    t: f64,       // simulated time (s)
    dt: f64,      // seconds per A-scan: 1/ascan_rate_hz, else 1/80_000
    rng: StdRng,
    c2c: std::sync::Arc<dyn rustfft::Fft<f32>>,
    tmp: Vec<Complex32>,
    noise: Normal<f32>,
    // ---- the reactive plant (see `advance_with_input`) ----
    /// Length of the spectrum the model emits: [`SPEC_BINS`] for a
    /// recipe-driven model, or the transform length of the mesh a closed loop
    /// runs (a shorter mesh is affordable, a longer one is not).
    spectrum_bins: usize,
    /// Every constant the plant uses, resolved from `config/sources.json` at
    /// construction. There is no default: a missing key panics in `new`.
    plant: PlantConstants,
    /// True keyhole depth of the reactive plant, in **µm** (0 before the first
    /// `advance_with_input`).
    depth_um: f64,
    /// Top and bottom sheet of the joint being welded, in µm. The steady-state
    /// depth map is clamped to `top_um + bottom_um`.
    joint: (f64, f64),
    /// Peak temperature at the probe, in °C (a thermal lag of the delivered
    /// power; see [`PlantConstants::temp_ss_c`]).
    temp_c: f64,
    /// How much of the keyhole light comes back: `1.0` when the OCT spot sits
    /// on the keyhole, `0.0` when it has moved off it (then the A-scan is
    /// dark). Set by a scenario's beam offset.
    measurement_gain: f32,
    /// µm per depth bin of the recipe (`physics.depth_bin_um`); `None` when the
    /// recipe carries no `physics` block, i.e. no length scale at all.
    depth_bin_um: Option<f64>,
    /// Whether the steady-state map wanted more depth than the joint has: the
    /// keyhole has left the joint (blow-through), which a verdict treats as
    /// scrap rather than as a depth.
    blow_through: bool,
    /// Whether the reactive state has been initialised (the depth starts at the
    /// steady state of the first input rather than at an arbitrary zero).
    reactive_ready: bool,
}

impl KeyholeModel {
    /// Build a model from a recipe, reading every plant constant from
    /// `config/sources.json`.
    ///
    /// **Fails closed**: the ledger is compiled in with `include_str!` (a
    /// missing file does not build), and a required key that is absent panics
    /// out of here with the key's name — there is no silent default anywhere.
    pub fn new(cfg: SimConfig) -> Self {
        Self::with_sources(cfg, Sources::load())
    }

    /// [`KeyholeModel::new`] against an explicit ledger, for a caller that
    /// reads its constants from somewhere else (a test of the fail-closed
    /// path, a tool diffing two ledgers).
    pub fn with_sources(cfg: SimConfig, sources: &Sources) -> Self {
        Self::build(cfg, sources, SPEC_BINS)
    }

    /// A model whose spectrum has `spectrum_bins` samples, for a closed loop
    /// that runs the chain on a mesh of that transform length.
    ///
    /// The recipe **must** carry a `physics` block: without `depth_bin_um`
    /// there is no length scale, so the plant cannot put the keyhole at a depth
    /// bin at all (it panics, naming the reason, rather than guessing one).
    pub fn reactive(cfg: SimConfig, sources: &Sources, spectrum_bins: usize) -> Self {
        assert!(
            spectrum_bins.is_power_of_two() && spectrum_bins >= 32,
            "the reactive plant needs a power-of-two spectrum length >= 32, got {spectrum_bins}"
        );
        assert!(
            cfg.physics
                .as_ref()
                .map(|p| p.depth_bin_um.is_finite() && p.depth_bin_um > 0.0)
                .unwrap_or(false),
            "the reactive plant needs a recipe with a physics block carrying a positive \
             depth_bin_um: without it there is no length scale to weld in"
        );
        Self::build(cfg, sources, spectrum_bins)
    }

    fn build(cfg: SimConfig, sources: &Sources, spectrum_bins: usize) -> Self {
        // Fail closed first: resolve every constant before anything else
        // exists, so a missing key panics out of the constructor.
        let plant = PlantConstants::from_sources(sources);
        let dt = 1.0 / ascan_rate_hz_of(&cfg);
        let rng = StdRng::seed_from_u64(cfg.seed);
        let noise = Normal::new(0.0, cfg.noise_amp.max(1e-6)).unwrap();
        let mut planner = FftPlanner::<f32>::new();
        let c2c = planner.plan_fft_inverse(spectrum_bins);
        let tmp = vec![Complex32::new(0.0, 0.0); spectrum_bins];
        let depth_bin_um = cfg
            .physics
            .as_ref()
            .map(|p| f64::from(p.depth_bin_um))
            .filter(|v| v.is_finite() && *v > 0.0);
        KeyholeModel {
            cfg,
            t: 0.0,
            dt,
            rng,
            c2c,
            tmp,
            noise,
            spectrum_bins,
            plant,
            depth_um: 0.0,
            joint: (0.0, 0.0),
            temp_c: AMBIENT_C,
            measurement_gain: 1.0,
            depth_bin_um,
            blow_through: false,
            reactive_ready: false,
        }
    }

    /// The constants this plant runs on, all of them from the ledger.
    pub fn plant(&self) -> &PlantConstants {
        &self.plant
    }

    /// The joint the plant is welding, as `(top_um, bottom_um)`.
    pub fn joint_um(&self) -> (f64, f64) {
        self.joint
    }

    /// Weld a different joint: the steady-state depth map is clamped to
    /// `top_um + bottom_um` from the next A-scan on.
    pub fn set_joint(&mut self, top_um: f64, bottom_um: f64) {
        assert!(top_um.is_finite() && top_um > 0.0, "top_um must be positive: {top_um}");
        assert!(bottom_um.is_finite() && bottom_um >= 0.0, "bottom_um must be >= 0: {bottom_um}");
        self.joint = (top_um, bottom_um);
    }

    /// How much keyhole light comes back (`1.0` = the OCT spot is on the
    /// keyhole, `0.0` = it has moved off and the A-scan is dark).
    pub fn measurement_gain(&self) -> f32 {
        self.measurement_gain
    }

    /// Scale the returning keyhole light by `gain` (a beam offset scenario).
    pub fn set_measurement_gain(&mut self, gain: f32) {
        assert!(gain.is_finite() && (0.0..=1.0).contains(&gain), "gain must be in 0..=1: {gain}");
        self.measurement_gain = gain;
    }

    /// µm per depth bin of the recipe, when it carries a `physics` block.
    pub fn depth_bin_um(&self) -> Option<f64> {
        self.depth_bin_um
    }

    /// Number of samples of the spectrum the model emits.
    pub fn spectrum_bins(&self) -> usize {
        self.spectrum_bins
    }

    /// The **true** keyhole depth of the reactive plant, in µm.
    pub fn true_depth_um(&self) -> f64 {
        self.depth_um
    }

    /// Whether the steady-state map is asking for more depth than the joint
    /// has: the keyhole has left the joint (blow-through).
    pub fn blow_through(&self) -> bool {
        self.blow_through
    }

    /// Peak temperature at the probe, in °C.
    pub fn peak_temp_c(&self) -> f64 {
        self.temp_c
    }

    /// Generate the next A-scan **of a keyhole that answers the laser**, and
    /// advance simulated time.
    ///
    /// This is the plant §15's `control::step` was missing: `advance()` reads a
    /// script (`depth0_bins`, `osc_hz`, the defect windows), while this reads
    /// the *power and speed the loop just asked for* and moves the keyhole
    /// towards the depth they imply. **Model-level only: it predicts no weld
    /// penetration** — the steady depth comes from a three-anchor map, not from
    /// a fit (see [`plant`]'s module docs).
    ///
    /// ```text
    /// d_ss   = clamp( k * P^(1/4) * (v/v_anchor)^-1 , 0, top_um + bottom_um )
    /// d_dot  = (d_ss - d) / tau      tau = d_ss / v*  when growing (Semak)
    ///                                      = Kroos collapse time when closing
    /// T_dot  = (T_ss(P) - T) / thermal_tau                    (a labelled choice)
    /// ```
    ///
    /// The A-scan is the depth-domain reflectivity of a keyhole bottom at
    /// `depth_um / depth_bin_um`, inverse-transformed, AC-coupled and
    /// Hann-windowed — the shape the chain's FFT expects — with the recipe's
    /// noise and peak amplitude, scaled by [`KeyholeModel::measurement_gain`].
    /// `power_w` is the power the laser **delivers** (after its lag and offset)
    /// and `speed_mm_s` the seam's travel speed; both must be finite, and the
    /// speed positive. Panics when the recipe has no `physics` block (no length
    /// scale) or when no joint has been set.
    pub fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        assert!(
            power_w.is_finite() && power_w >= 0.0,
            "the plant needs a finite, non-negative power, got {power_w}"
        );
        assert!(
            speed_mm_s.is_finite() && speed_mm_s > 0.0,
            "the plant needs a finite, positive speed, got {speed_mm_s}"
        );
        let bin_um = self.depth_bin_um.unwrap_or_else(|| {
            panic!(
                "the reactive plant needs a physics block with depth_bin_um: '{}' has none, \
                 so there is no length scale to put the keyhole in",
                "this recipe"
            )
        });
        assert!(self.joint.0 > 0.0, "call KeyholeModel::set_joint before advance_with_input");

        let (top_um, bottom_um) = self.joint;
        let (d_ss, blow_through) =
            self.plant
                .d_ss_um(power_w, speed_mm_s, top_um, bottom_um);
        // The depth starts at the steady state of the first input, and the
        // thermal state at that power's steady temperature: the model begins
        // mid-seam, not with a cold keyhole.
        if !self.reactive_ready {
            self.depth_um = d_ss;
            self.temp_c = self.plant.temp_ss_c(power_w);
            self.reactive_ready = true;
        }
        let tau = self.plant.tau_s(self.depth_um, d_ss);
        let a = (self.dt / tau).clamp(0.0, 1.0);
        self.depth_um += (d_ss - self.depth_um) * a;
        let t_ss = self.plant.temp_ss_c(power_w);
        let b = (self.dt / self.plant.thermal_tau_s).clamp(0.0, 1.0);
        self.temp_c += (t_ss - self.temp_c) * b;
        self.blow_through = blow_through;

        let z = (self.depth_um / bin_um) as f32;
        self.t += self.dt;
        self.emit_reactive(z)
    }

    /// The A-scan of a keyhole bottom at depth bin `z`: its depth-domain
    /// reflectivity, inverse-transformed, with the recipe's noise, scaled by
    /// the measurement gain.
    ///
    /// Deliberately *not* the legacy `advance()` recipe (a DC pedestal, clipped
    /// at zero): that one is the browser demo's contract and stays untouched.
    /// This one is what an OCT chain's FFT wants — a zero-mean interferogram
    /// whose magnitude peaks at `z` — so the peak the chain finds is the
    /// keyhole and not bin 0. No window is applied: a narrow depth-domain
    /// reflectivity already inverse-transforms into a compact wavepacket at the
    /// start of the A-scan, and windowing it would throw the keyhole away with
    /// the edges.
    fn emit_reactive(&mut self, z: f32) -> Vec<f32> {
        let cfg = &self.cfg;
        let n = self.spectrum_bins;
        self.tmp.fill(Complex32::new(0.0, 0.0));
        let w = cfg.peak_width_bins;
        let nf = n as f32;
        for (b, slot) in self.tmp.iter_mut().enumerate() {
            let d1 = (b as f32 - z) / w;
            let d2 = (nf - b as f32 - z) / w;
            let g = (-0.5 * d1 * d1).exp() + (-0.5 * d2 * d2).exp();
            *slot = Complex32::new(cfg.peak_amp * g, 0.0);
        }
        self.c2c.process(&mut self.tmp);
        let mut spec = vec![0.0f32; n];
        for (i, c) in self.tmp.iter().enumerate() {
            let noise: f32 = if cfg.noise_amp > 0.0 {
                self.noise.sample(&mut self.rng)
            } else {
                0.0
            };
            // The whole A-scan — signal and its noise — is scaled by the
            // measurement gain: a spot that misses the keyhole returns silence
            // (a dark A-scan, which §15's law holds the operating point on)
            // rather than detector noise it could mistake for a depth.
            spec[i] = ((c.re + noise) * self.measurement_gain) as f32;
        }
        spec
    }


    fn frame(&self) -> u64 {
        (self.t / self.dt) as u64
    }

    /// Seconds per A-scan: `1 / physics.ascan_rate_hz`, else `1 / 80_000`.
    pub fn dt_s(&self) -> f64 {
        self.dt
    }

    /// A-scan rate of the model's time base in Hz (`physics.ascan_rate_hz`,
    /// else the legacy 80 kHz).
    pub fn ascan_rate_hz(&self) -> f64 {
        ascan_rate_hz_of(&self.cfg)
    }

    /// Simulated time in seconds of the next A-scan the model will produce
    /// (0.0 before the first `advance()`; frame `i` is at `i / ascan_rate_hz`).
    pub fn time_s(&self) -> f64 {
        self.t
    }

    /// The recipe's `physics` block, when it carries one.
    pub fn physics(&self) -> Option<&Physics> {
        self.cfg.physics.as_ref()
    }

    /// Deterministic [0,1) per-frame value (LCG), mirror of train_model.py hash01.
    fn hash01(k: u64) -> f32 {
        let s = k.wrapping_mul(2_654_435_761).wrapping_add(40_503);
        ((s >> 16) & 0x7fff) as f32 / 32_767.0
    }

    /// Current keyhole depth in bins (before advancing).
    pub fn depth(&self) -> f32 {
        let cfg = &self.cfg;
        let mut z = cfg.depth0_bins
            + cfg.osc_amp_bins * (2.0 * std::f64::consts::PI * cfg.osc_hz * self.t).sin() as f32;
        for &(t0, t1, kind) in &cfg.defects {
            if self.t < t0 || self.t > t1 {
                continue;
            }
            let p = ((self.t - t0) / (t1 - t0)).clamp(0.0, 1.0) as f32;
            z = match kind {
                Defect::None => z,
                // steady ±30-bin scattered-reflection jitter: per-sample steps
                // > spike_delta, so spatter_rate (fast-step count) can see it.
                Defect::Spatter => z + (Self::hash01(self.frame()) * 2.0 - 1.0) * 30.0,
                Defect::Pore => z * (1.0 - 0.35 * (0.5 + 0.5 * (p * 12.0).sin())),
                // onset dip (0.80x) so the first incomplete windows carry a
                // low-mean signature instead of a high-std one (which read as
                // humping); floor 0.35z unchanged.
                Defect::Incomplete => z * (0.80 - 0.45 * p),
                // fast ±20-bin oscillation that stays above the penetration
                // threshold: high std without pore-dropout crossings.
                Defect::Humping => z + 20.0 * (p * 24.0).sin(),
            };
        }
        z.clamp(1.0, self.spectrum_bins as f32 * 0.45)
    }

    /// Current keyhole depth in **micrometres** when the recipe carries a
    /// `physics` block: `depth() * physics.depth_bin_um`. Without one there is
    /// no length scale and the legacy value is returned unchanged: the raw
    /// depth in bins (one bin = one unit).
    pub fn depth_um(&self) -> f32 {
        match &self.cfg.physics {
            Some(ph) => ph.depth_um(self.depth()),
            None => self.depth(),
        }
    }

    /// Generate the next interferometric spectrum and advance simulated time.
    pub fn advance(&mut self) -> Vec<f32> {
        let z = self.depth();
        let cfg = &self.cfg;
        // depth-domain reflectivity: gaussian peak at z (Hermitian-symmetric
        // so the inverse FFT yields a real-valued spectrum).
        self.tmp.fill(Complex32::new(0.0, 0.0));
        let w = cfg.peak_width_bins;
        let n = self.spectrum_bins;
        for b in 0..n {
            let d1 = (b as f32 - z) / w;
            let d2 = (n as f32 - b as f32 - z) / w;
            let g = (-0.5 * d1 * d1).exp() + (-0.5 * d2 * d2).exp();
            self.tmp[b] = Complex32::new(cfg.peak_amp * g, 0.0);
        }
        self.c2c.process(&mut self.tmp);
        let mut spec = vec![0.0f32; n];
        for (i, c) in self.tmp.iter().enumerate() {
            let v = c.re + cfg.dc_level;
            let n: f32 = if cfg.noise_amp > 0.0 { self.noise.sample(&mut self.rng) } else { 0.0 };
            spec[i] = (v + n).max(0.0);
        }
        self.t += self.dt;
        spec
    }
}
