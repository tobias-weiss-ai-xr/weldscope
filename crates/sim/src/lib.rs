#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(seed: u64) -> SimConfig {
        SimConfig {
            seed,
            noise_amp: 0.0,
            dc_level: 0.0,
            peak_amp: 100.0,
            peak_width_bins: 4.0,
            depth0_bins: 300.0,
            osc_amp_bins: 10.0,
            osc_hz: 100.0,
            defects: vec![],
            physics: None,
            surface_amp: 0.0,
            secondary_amp: 0.0,
            detector_noise_amp: 0.0,
        }
    }

    #[test]
    fn depth_stays_in_bounds() {
        let mut m = KeyholeModel::new(cfg(7));
        for _ in 0..1000 {
            m.advance();
        }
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
        for _ in 0..5000 {
            lo = lo.min(m.depth());
            m.advance();
        }
        assert!(lo < 200.0, "incomplete should drop depth, min={lo}");
    }

    #[test]
    fn spectrum_is_deterministic_for_seed() {
        let a = {
            let mut m = KeyholeModel::new(cfg(7));
            m.advance()
        };
        let b = {
            let mut m = KeyholeModel::new(cfg(7));
            m.advance()
        };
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
mod detector_noise;
mod joint;
mod machine;
mod measurement_gain;
mod plant;
mod sources;
mod surface_secondary;

pub use actuator::{Actuator, MAX_ADJUST};
pub use detector_noise::{DetectorNoise, DEFAULT_DETECTOR_NOISE_AMP};
pub use joint::{Joint, DEFAULT_BOTTOM_PENETRATION_PCT, JOINTS_DIR};
pub use machine::{fresnel_absorbance, MachineError, MachineSample, WeldingMachine};
pub use measurement_gain::spot_overlap;
pub use plant::{PlantConstants, AMBIENT_C};
pub use sources::{LedgerEntry, Sources, EMBEDDED, LEDGER_PATH};
pub use surface_secondary::{Reflectors, DEFAULT_SECONDARY_AMP, DEFAULT_SURFACE_AMP};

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
    pub noise_amp: f32,       // additive gaussian noise on the spectrum
    pub dc_level: f32,        // DC pedestal
    pub peak_amp: f32,        // keyhole reflection amplitude
    pub peak_width_bins: f32, // keyhole peak width in depth bins
    pub depth0_bins: f32,     // nominal keyhole depth (bins)
    pub osc_amp_bins: f32,    // keyhole oscillation amplitude
    pub osc_hz: f64,          // keyhole oscillation frequency
    pub defects: Vec<(f64, f64, Defect)>, // (start_s, end_s, kind)
    /// Physical units of the sensor; `None` = legacy behaviour (bins, 80 kHz).
    #[serde(default)]
    pub physics: Option<Physics>,
    /// Surface reflection at depth bin 0, as a fraction of `peak_amp`
    /// ([`DEFAULT_SURFACE_AMP`]). Read by the **reactive** plant only: the
    /// legacy `advance()` recipe ignores it, so every old preset keeps its
    /// behaviour. **A model choice**, see the `surface_secondary` module.
    #[serde(default = "surface_secondary::default_surface_amp")]
    pub surface_amp: f32,
    /// Secondary reflection at `2 x keyhole depth`, as a fraction of
    /// `peak_amp` ([`DEFAULT_SECONDARY_AMP`]). Reactive plant only, as above.
    #[serde(default = "surface_secondary::default_secondary_amp")]
    pub secondary_amp: f32,
    /// Additive detector noise, applied **after** the measurement gain so a
    /// dark (offset) A-scan still carries it ([`DEFAULT_DETECTOR_NOISE_AMP`]).
    /// Reactive plant only, as above.
    #[serde(default = "detector_noise::default_detector_noise_amp")]
    pub detector_noise_amp: f32,
}

/// A deterministic depth disturbance of the reactive keyhole: the model of a
/// **spatter / instability** event a scenario can schedule.
///
/// **Both figures are model choices, not measurements.** Will et al. 2022
/// (doi:10.3390/mi13111937) couple spatter to melt-pool *fluctuation*, which is
/// what this disturbance adds to the depth; neither that paper nor any other in
/// the corpus states an amplitude or a frequency for the keyhole's depth
/// excursion, so the scenario file carries both and labels them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthDisturbance {
    /// Half-amplitude of the depth excursion, in µm.
    pub amp_um: f64,
    /// Frequency of the deterministic oscillation, in Hz.
    pub freq_hz: f64,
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
    t: f64,  // simulated time (s)
    dt: f64, // seconds per A-scan: 1/ascan_rate_hz, else 1/80_000
    rng: StdRng,
    c2c: std::sync::Arc<dyn rustfft::Fft<f32>>,
    tmp: Vec<Complex32>,
    noise: Normal<f32>,
    /// Detector noise of the reactive plant: drawn **after** the measurement
    /// gain, so an A-scan that has lost the keyhole still carries it.
    detector_noise: DetectorNoise,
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
    /// The depth the last emitted A-scan actually showed, in **µm**:
    /// `depth_um` plus the scheduled spatter/instability excursion
    /// ([`DepthDisturbance`]), clamped to what the profile can image. Equal to
    /// `depth_um` while no disturbance is scheduled.
    depth_now_um: f64,
    /// The deterministic spatter/instability excursion a scenario scheduled
    /// (`None` = none), see [`KeyholeModel::set_spatter`].
    disturbance: Option<DepthDisturbance>,
    /// Extra depth-bin width of the reflectors from a focal offset
    /// (`set_defocus_um`). `0.0` when the OCT spot is focused; positive
    /// broadening is the model of a defocused spot, not a measured PSF.
    defocus_width_bins: f32,
    /// Keyhole lag behind the processing beam: `coeff * speed`, in µm. Default
    /// `0.0`; [`KeyholeModel::set_keyhole_lag_um_per_mm_s`] turns it on. The
    /// coefficient is a labelled model choice, not a measured lag.
    keyhole_lag_um_per_mm_s: f64,
    /// Depth-fluctuation standard deviation, in µm. Default `0.0`;
    /// [`KeyholeModel::set_keyhole_fluctuation_std_um`] turns it on. The
    /// amplitude is a labelled model choice, not a measured fluctuation.
    keyhole_fluctuation_std_um: f64,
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
        let detector_noise = DetectorNoise::new(cfg.detector_noise_amp);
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
            detector_noise,
            spectrum_bins,
            plant,
            depth_um: 0.0,
            depth_now_um: 0.0,
            disturbance: None,
            defocus_width_bins: 0.0,
            keyhole_lag_um_per_mm_s: 0.0,
            keyhole_fluctuation_std_um: 0.0,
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
        assert!(
            top_um.is_finite() && top_um > 0.0,
            "top_um must be positive: {top_um}"
        );
        assert!(
            bottom_um.is_finite() && bottom_um >= 0.0,
            "bottom_um must be >= 0: {bottom_um}"
        );
        self.joint = (top_um, bottom_um);
    }

    /// How much keyhole light comes back (`1.0` = the OCT spot is on the
    /// keyhole, `0.0` = it has moved off and the A-scan is dark).
    pub fn measurement_gain(&self) -> f32 {
        self.measurement_gain
    }

    /// Scale the returning keyhole light by `gain` (a beam offset scenario).
    pub fn set_measurement_gain(&mut self, gain: f32) {
        assert!(
            gain.is_finite() && (0.0..=1.0).contains(&gain),
            "gain must be in 0..=1: {gain}"
        );
        self.measurement_gain = gain;
    }

    /// Move the OCT spot `offset_um` off the keyhole and return the gain that
    /// leaves: [`spot_overlap`] `max(0, 1 - (offset / spot)^2)` on the ledger's
    /// own spot (`sensor.oct_spot_um`). **One spot diameter is dark**, half a
    /// spot keeps 75 %. A model choice, not a measured reflectivity curve.
    pub fn set_beam_offset_um(&mut self, offset_um: f64) -> f32 {
        let gain = spot_overlap(offset_um, self.plant.oct_spot_um);
        self.measurement_gain = gain;
        gain
    }

    /// Schedule a deterministic **spatter / instability** excursion of the
    /// keyhole depth: `amp_um` half-amplitude, `freq_hz` oscillation, from the
    /// next A-scan on. Both are model choices a scenario file carries — see
    /// [`DepthDisturbance`]. `amp_um = 0` clears it.
    pub fn set_spatter(&mut self, amp_um: f64, freq_hz: f64) {
        assert!(
            amp_um.is_finite() && amp_um >= 0.0,
            "the spatter amplitude must be finite and non-negative, got {amp_um}"
        );
        assert!(
            freq_hz.is_finite() && freq_hz > 0.0,
            "the spatter frequency must be finite and positive, got {freq_hz}"
        );
        self.disturbance = (amp_um > 0.0).then_some(DepthDisturbance { amp_um, freq_hz });
    }

    /// The spatter/instability excursion scheduled on this plant, if any.
    pub fn disturbance(&self) -> Option<DepthDisturbance> {
        self.disturbance
    }

    /// Defocus the OCT spot by `defocus_um`: broaden every reflector's depth
    /// Gaussian by `defocus_um / depth_bin_um` bins. **A model choice**, not a
    /// measured point-spread function: Brezan et al. 2023
    /// (doi:10.2351/7.0000803) name focal offset as a disturbance, but state no
    /// blur width. Returns the extra width in bins.
    pub fn set_defocus_um(&mut self, defocus_um: f64) -> f32 {
        assert!(
            defocus_um.is_finite() && defocus_um >= 0.0,
            "the focal offset must be finite and non-negative, got {defocus_um}"
        );
        let bin = self.depth_bin_um.unwrap_or_else(|| {
            panic!(
                "the reactive plant needs a physics block with depth_bin_um to turn a focal                  offset into depth bins: this recipe has none"
            )
        });
        let width = (defocus_um / bin) as f32;
        self.defocus_width_bins = width;
        width
    }

    /// Extra depth-bin width from the current focal offset (`0.0` when focused).
    pub fn defocus_width_bins(&self) -> f32 {
        self.defocus_width_bins
    }

    /// Set the keyhole-lag coefficient: `lag_um = coeff * speed_mm_s`.
    /// `coeff` is a labelled model choice, not a measured lag. `0.0` turns it off.
    pub fn set_keyhole_lag_um_per_mm_s(&mut self, coeff: f64) {
        assert!(
            coeff.is_finite() && coeff >= 0.0,
            "the keyhole-lag coefficient must be finite and non-negative, got {coeff}"
        );
        self.keyhole_lag_um_per_mm_s = coeff;
    }

    /// The modelled keyhole lag at `speed_mm_s`, in µm.
    pub fn keyhole_lag_um(&self, speed_mm_s: f64) -> f64 {
        self.keyhole_lag_um_per_mm_s * speed_mm_s.max(0.0)
    }

    /// Set the depth-fluctuation standard deviation, in µm. `std` is a labelled
    /// model choice, not a measured fluctuation. `0.0` turns it off.
    pub fn set_keyhole_fluctuation_std_um(&mut self, std: f64) {
        assert!(
            std.is_finite() && std >= 0.0,
            "the keyhole-fluctuation standard deviation must be finite and non-negative, got {std}"
        );
        self.keyhole_fluctuation_std_um = std;
    }

    /// The deterministic per-frame fluctuation at `frame`, in µm: a hash-based
    /// excursion with the configured standard deviation. It is not a random
    /// draw from a measured distribution.
    pub fn keyhole_fluctuation_um(&self, frame: u64) -> f64 {
        self.keyhole_fluctuation_std_um * (f64::from(Self::hash01(frame) * 2.0 - 1.0))
    }

    /// µm per depth bin of the recipe, when it carries a `physics` block.
    pub fn depth_bin_um(&self) -> Option<f64> {
        self.depth_bin_um
    }

    /// Number of samples of the spectrum the model emits.
    pub fn spectrum_bins(&self) -> usize {
        self.spectrum_bins
    }

    /// The **true** keyhole depth of the reactive plant, in µm: the depth the
    /// last emitted A-scan showed, i.e. the plant's depth *including* a
    /// scheduled spatter/instability excursion ([`KeyholeModel::set_spatter`]),
    /// the modelled keyhole lag and the per-frame fluctuation.
    pub fn true_depth_um(&self) -> f64 {
        self.depth_now_um
    }

    /// The reactive plant's own depth state in µm — the two-time-constant ODE
    /// on the steady-depth map, **without** any scheduled spatter excursion.
    /// Equal to [`KeyholeModel::true_depth_um`] while no disturbance is set.
    pub fn map_depth_um(&self) -> f64 {
        self.depth_um
    }

    /// The depth excursion a scheduled spatter/instability disturbance adds at
    /// simulated time `t_s` on A-scan number `frame`, in µm (0 when none is
    /// scheduled).
    ///
    /// Deterministic by construction: half a sine at `freq_hz` (the
    /// *instability*) and half a per-frame jitter from the same [0,1) hash the
    /// legacy scripted `Defect::Spatter` uses (the *spatter*). **A model
    /// choice**: no paper in the corpus states either the amplitude or the
    /// frequency of the excursion (see [`DepthDisturbance`]).
    pub fn disturbance_um(&self, t_s: f64, frame: u64) -> f64 {
        match self.disturbance {
            None => 0.0,
            Some(d) if d.amp_um <= 0.0 => 0.0,
            Some(d) => {
                let tone = (2.0 * std::f64::consts::PI * d.freq_hz * t_s).sin();
                let jitter = f64::from(Self::hash01(frame) * 2.0 - 1.0);
                d.amp_um * (0.5 * tone + 0.5 * jitter)
            }
        }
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
    /// The A-scan is the depth-domain reflectivity of three reflectors — the
    /// keyhole bottom at `depth_um / depth_bin_um` (dominant), the workpiece
    /// surface at bin 0 and a second-surface reflection at twice the depth —
    /// inverse-transformed into one signed interferogram with the recipe's
    /// noise, scaled by [`KeyholeModel::measurement_gain`], plus detector noise
    /// the gain does not scale (see [`KeyholeModel::emit_reactive`] for the
    /// exact recipe and which parts are model choices). A scheduled spatter
    /// excursion ([`KeyholeModel::set_spatter`]) moves the depth it shows.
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
        assert!(
            self.joint.0 > 0.0,
            "call KeyholeModel::set_joint before advance_with_input"
        );

        let (top_um, bottom_um) = self.joint;
        let (d_ss, blow_through) = self.plant.d_ss_um(power_w, speed_mm_s, top_um, bottom_um);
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

        // The depth this A-scan shows: the plant's state plus whatever
        // spatter/instability excursion a scenario scheduled. The *truth* is
        // reported unclamped; only the emitted depth bin saturates, at the last
        // bin the profile can image (0.45 x spectrum_bins, the legacy path's
        // own ceiling), because a deeper keyhole has no bin to live in.
        let frame = self.frame();
        let lag = self.keyhole_lag_um(speed_mm_s);
        let fluct = self.keyhole_fluctuation_um(frame);
        let shown = self.depth_um - lag + fluct + self.disturbance_um(self.t, frame);
        self.depth_now_um = shown;
        let z = ((shown / bin_um) as f32).clamp(1.0, self.spectrum_bins as f32 * 0.45);
        self.t += self.dt;
        self.emit_reactive(z)
    }

    /// The A-scan of a keyhole bottom at depth bin `z`, in the **depth
    /// domain**: three reflectors — the keyhole at `z` (dominant), the
    /// workpiece surface at bin 0 and a second-surface reflection at `2z` —
    /// inverse-transformed into one interferogram, with the recipe's noise,
    /// scaled by the measurement gain, plus detector noise that the gain does
    /// *not* scale.
    ///
    /// ```text
    /// R[b] = peak_amp * ( 1.00 * G(b - z)                 <- keyhole bottom
    ///                   + surface_amp   * G(b)            <- workpiece surface
    ///                   + secondary_amp * G(b - 2z) )     <- second surface
    /// x[n] = IFFT(R)[n] + noise_amp * N(0,1)              <- sample noise
    /// A[n] = x[n] * measurement_gain + detector_noise_amp * N(0,1)
    /// ```
    ///
    /// * **The three amplitudes are model choices** ([`DEFAULT_SURFACE_AMP`],
    ///   [`DEFAULT_SECONDARY_AMP`]): no paper in the corpus states how bright
    ///   the surface or a multiple reflection is next to the keyhole bottom.
    ///   Fleming et al. 2023 (doi:10.1016/j.addma.2023.103798) only report that
    ///   such multiple-reflection outliers exist. Both sit *under* the keyhole,
    ///   so the dominant peak §11's search returns is still the keyhole.
    /// * **A reflector deeper than the profile extends is not imaged**: the
    ///   real-valued A-scan only carries `spectrum_bins / 2` independent depth
    ///   bins, so the secondary reflection is emitted only while `2z` lies
    ///   inside them. Past that it is out of the measuring range, not aliased
    ///   back into it.
    /// * **Detector noise is added after the gain** and is therefore the one
    ///   thing a dark A-scan still has: an offset that loses the keyhole loses
    ///   the keyhole peak and *keeps* the detector floor, which is what a real
    ///   offset A-scan looks like.
    ///
    /// Deliberately *not* the legacy `advance()` recipe (a DC pedestal, clipped
    /// at zero): that one is the browser demo's contract and stays untouched.
    /// This one is what an OCT chain's FFT wants — a signed interferogram whose
    /// magnitude peaks at `z`. No window is applied: a narrow depth-domain
    /// reflectivity already inverse-transforms into a compact wavepacket at the
    /// start of the A-scan, and windowing it would throw the keyhole away with
    /// the edges. The surface reflection at bin 0 is the A-scan's one DC term:
    /// a reflector at zero depth *is* a constant, so the A-scan is not
    /// zero-mean any more — it is zero-mean apart from the surface return.
    fn emit_reactive(&mut self, z: f32) -> Vec<f32> {
        let cfg = &self.cfg;
        let n = self.spectrum_bins;
        let w = cfg.peak_width_bins + self.defocus_width_bins;
        // The three reflectors of this A-scan, dominant one first (see
        // `surface_secondary`): the keyhole at `z`, the surface at bin 0 and a
        // second-surface return at `2z` — dropped, not aliased, once `2z` leaves
        // the depth range a real-valued A-scan can image.
        let reflectors = Reflectors::new(z, cfg.surface_amp, cfg.secondary_amp);
        self.tmp.fill(Complex32::new(0.0, 0.0));
        for (b, slot) in self.tmp.iter_mut().enumerate() {
            *slot = Complex32::new(cfg.peak_amp * reflectors.at(b, n, w), 0.0);
        }
        self.c2c.process(&mut self.tmp);
        let mut spec = vec![0.0f32; n];
        for (i, c) in self.tmp.iter().enumerate() {
            let noise: f32 = if cfg.noise_amp > 0.0 {
                self.noise.sample(&mut self.rng)
            } else {
                0.0
            };
            // The returning light — signal and its noise — is scaled by the
            // measurement gain: a spot that misses the keyhole loses the
            // keyhole peak.
            let returned = (c.re + noise) * self.measurement_gain;
            // Detector noise is what the detector adds regardless of how much
            // light came back, so the gain must not scale it: a dark A-scan is
            // dark *at the keyhole*, not free of noise (see `detector_noise`).
            spec[i] = returned + self.detector_noise.sample(&mut self.rng);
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
            let n: f32 = if cfg.noise_amp > 0.0 {
                self.noise.sample(&mut self.rng)
            } else {
                0.0
            };
            spec[i] = (v + n).max(0.0);
        }
        self.t += self.dt;
        spec
    }
}

// ---------------------------------------------------------------------------
// SIM-REALISM: the reactive A-scan's three reflectors, its detector noise, the
// overlap law and the spatter disturbance. Unit tests, because they read the
// depth domain the emitted interferogram inverse-transforms to — that needs the
// crate's own `rustfft`, which an integration test of the public API has not.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod realism {
    use super::*;

    /// A 250 kHz recipe with a length scale on a `bins`-point spectrum, with
    /// the three realism amplitudes spelled out rather than defaulted.
    fn recipe(bins_surface: f32, secondary: f32, detector: f32) -> SimConfig {
        SimConfig {
            seed: 11,
            noise_amp: 0.0,
            dc_level: 0.0,
            peak_amp: 120.0,
            peak_width_bins: 5.333,
            depth0_bins: 400.0,
            osc_amp_bins: 0.0,
            osc_hz: 120.0,
            defects: vec![],
            physics: Some(Physics {
                name: "test sensor".to_string(),
                source: "a test recipe, not a datasheet".to_string(),
                ascan_rate_hz: 250_000.0,
                axial_resolution_um: 12.0,
                depth_range_mm: [0.0, 2.048],
                wavelength_nm: [820.0, 860.0],
                depth_bin_um: 8.0,
            }),
            surface_amp: bins_surface,
            secondary_amp: secondary,
            detector_noise_amp: detector,
        }
    }

    /// The legacy recipe shape (no `physics` block): the demo's own contract.
    fn legacy_cfg(seed: u64) -> SimConfig {
        SimConfig {
            seed,
            noise_amp: 4.0,
            dc_level: 50.0,
            peak_amp: 120.0,
            peak_width_bins: 4.0,
            depth0_bins: 300.0,
            osc_amp_bins: 10.0,
            osc_hz: 100.0,
            defects: vec![],
            physics: None,
            surface_amp: DEFAULT_SURFACE_AMP,
            secondary_amp: DEFAULT_SECONDARY_AMP,
            detector_noise_amp: DEFAULT_DETECTOR_NOISE_AMP,
        }
    }

    /// A reactive plant on a 512-point spectrum (256 depth bins = 2.048 mm, so
    /// `2 x keyhole depth` is still inside the profile), welding the Al-Cu tab.
    fn plant(cfg: SimConfig) -> KeyholeModel {
        let mut m = KeyholeModel::reactive(cfg, Sources::load(), 512);
        m.set_joint(450.0, 300.0);
        m
    }

    /// The depth domain of an emitted A-scan: the magnitude of its forward
    /// transform, one entry per depth bin — what the chain's FFT recovers.
    fn depth_domain(scan: &[f32]) -> Vec<f64> {
        let n = scan.len();
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let mut buf: Vec<Complex32> = scan.iter().map(|&v| Complex32::new(v, 0.0)).collect();
        let mut scratch = vec![Complex32::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        fft.process_with_scratch(&mut buf, &mut scratch);
        buf.iter().take(n / 2).map(|c| c.norm() as f64).collect()
    }

    fn rms(s: &[f32]) -> f64 {
        (s.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / s.len() as f64).sqrt()
    }

    #[test]
    fn the_reactive_ascan_has_a_surface_and_a_secondary_peak_under_the_keyhole() {
        let mut m = plant(recipe(DEFAULT_SURFACE_AMP, DEFAULT_SECONDARY_AMP, 0.0));
        let scan = m.advance_with_input(650.0, 175.0);
        let p = depth_domain(&scan);
        assert_eq!(p.len(), 256, "one depth bin per complex bin");

        // The dominant peak is the keyhole, where the plant says it is.
        let z = m.true_depth_um() / 8.0;
        let keyhole = p
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .expect("bins")
            .0;
        assert!(
            (keyhole as f64 - z).abs() <= 1.0,
            "the dominant peak must be the keyhole: bin {keyhole} vs depth {z}"
        );

        // The surface reflection: a real peak at depth bin 0, a quarter of the
        // keyhole's amplitude, and far above its own neighbourhood.
        assert!(p[0] > p[1] && p[0] > p[2], "bin 0 must be a local maximum");
        let surface_ratio = p[0] / p[keyhole];
        assert!(
            (surface_ratio - 0.25).abs() < 0.05,
            "surface/khole amplitude must be surface_amp = 0.25, got {surface_ratio}"
        );
        assert!(
            p[0] > 5.0 * p[20],
            "the surface peak must stand out: {} vs {}",
            p[0],
            p[20]
        );

        // The secondary reflection at exactly twice the keyhole depth.
        let secondary = (2.0 * z).round() as usize;
        assert!(
            secondary < p.len(),
            "2z must be inside this profile: {secondary}"
        );
        assert!(
            p[secondary] > p[secondary - 1] && p[secondary] > p[secondary + 1],
            "2z must be a local maximum: {} vs {} and {}",
            p[secondary],
            p[secondary - 1],
            p[secondary + 1]
        );
        let secondary_ratio = p[secondary] / p[keyhole];
        assert!(
            (secondary_ratio - 0.15).abs() < 0.05,
            "secondary/khole amplitude must be secondary_amp = 0.15, got {secondary_ratio}"
        );

        // Keyhole > surface > secondary: the chain's argmax cannot drift.
        assert!(p[keyhole] > p[0] && p[0] > p[secondary]);
    }

    #[test]
    fn a_reflector_past_the_profile_extent_is_not_imaged() {
        // A 256-point spectrum: 128 depth bins of 8 um = 1.024 mm, so the
        // keyhole at ~640 um sits at bin 80 and `2z` = 160 is out of range.
        // It must not alias back into the profile as a peak somewhere else.
        let mut m = KeyholeModel::reactive(
            recipe(DEFAULT_SURFACE_AMP, DEFAULT_SECONDARY_AMP, 0.0),
            Sources::load(),
            256,
        );
        m.set_joint(450.0, 300.0);
        let scan = m.advance_with_input(650.0, 175.0);
        let p = depth_domain(&scan);
        let z = m.true_depth_um() / 8.0;
        assert!(
            2.0 * z > p.len() as f64,
            "2z must be out of range for this test"
        );
        // Nothing past the keyhole's own width (5 x peak_width_bins) stands
        // above a 20th of it: no aliased secondary, no ghost.
        let from = z as usize + (5.0 * 5.333) as usize;
        assert!(
            from < p.len(),
            "the tail window must exist: {from} of {}",
            p.len()
        );
        let tail_max = p[from..].iter().cloned().fold(0.0, f64::max);
        let keyhole = p.iter().cloned().fold(0.0, f64::max);
        assert!(
            tail_max < 0.05 * keyhole,
            "an out-of-range secondary must vanish, not alias: {tail_max} vs {keyhole}"
        );
    }

    #[test]
    fn a_dark_ascan_keeps_the_detector_noise_and_loses_the_keyhole() {
        let mut m = plant(recipe(
            DEFAULT_SURFACE_AMP,
            DEFAULT_SECONDARY_AMP,
            DEFAULT_DETECTOR_NOISE_AMP,
        ));
        let loud = m.advance_with_input(650.0, 175.0);
        let z = (m.true_depth_um() / 8.0) as usize;
        m.set_measurement_gain(0.0);
        let dark = m.advance_with_input(650.0, 175.0);

        // Not silent — the detector floor is what a dark A-scan is made of.
        assert!(
            dark.iter().any(|v| *v != 0.0),
            "detector noise must survive"
        );
        assert!(
            (rms(&dark) - f64::from(DEFAULT_DETECTOR_NOISE_AMP)).abs() < 0.4,
            "a dark A-scan is the detector noise alone: rms {}",
            rms(&dark)
        );
        // And no keyhole: the depth it *was* at carries nothing above the floor.
        let (pl, pd) = (depth_domain(&loud), depth_domain(&dark));
        let dark_max = pd.iter().cloned().fold(0.0, f64::max);
        assert!(
            dark_max < 0.02 * pl[z],
            "a dark A-scan must have no keyhole peak: {dark_max} vs {}",
            pl[z]
        );
        assert!(
            pd[z] < 0.05 * pl[z],
            "specifically not at the keyhole bin: {} vs {}",
            pd[z],
            pl[z]
        );
    }

    #[test]
    fn the_overlap_law_is_dark_at_one_spot_diameter() {
        let spot = 34.0;
        assert!(
            (f64::from(spot_overlap(0.0, spot)) - 1.0).abs() < 1e-6,
            "on the keyhole: full return"
        );
        assert_eq!(
            f64::from(spot_overlap(spot, spot)),
            0.0,
            "one spot diameter: dark"
        );
        assert_eq!(
            f64::from(spot_overlap(2.0 * spot, spot)),
            0.0,
            "past it: still dark"
        );
        assert!(
            (f64::from(spot_overlap(spot / 2.0, spot)) - 0.75).abs() < 1e-6,
            "half a spot keeps 75 % (the parabola, not the old line's 50 %)"
        );
        // Monotone in the offset, and symmetric in its sign.
        let mut last = f64::MAX;
        for k in 0..=8 {
            let g = f64::from(spot_overlap(spot * k as f64 / 8.0, spot));
            assert!(
                g <= last,
                "the return must fall with the offset: {g} after {last}"
            );
            last = g;
        }
        assert_eq!(spot_overlap(-17.0, spot), spot_overlap(17.0, spot));
        // A spot that is not a usable diameter is refused, not divided by.
        for bad in [0.0, -1.0, f64::NAN] {
            assert!(std::panic::catch_unwind(|| spot_overlap(1.0, bad)).is_err());
        }
    }

    #[test]
    fn the_plant_sets_its_gain_from_the_overlap_law() {
        let mut m = plant(recipe(0.0, 0.0, 0.0));
        let spot = m.plant().oct_spot_um;
        assert!(
            (f64::from(m.set_beam_offset_um(spot))).abs() < 1e-6,
            "one spot: dark"
        );
        assert_eq!(m.measurement_gain(), 0.0);
        assert!((f64::from(m.set_beam_offset_um(0.0)) - 1.0).abs() < 1e-6);
        assert_eq!(m.measurement_gain(), 1.0, "back on the keyhole");
        assert!((f64::from(m.set_beam_offset_um(spot / 2.0)) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn a_scheduled_spatter_moves_the_depth_deterministically() {
        let cfg = recipe(0.0, 0.0, 0.0);
        let mut m = plant(cfg.clone());
        // Two identical plants, the same input, the same scheduled spatter:
        // identical traces, because the disturbance is a function of (t, frame).
        let mut twin = plant(cfg);
        m.set_spatter(40.0, 1_200.0);
        twin.set_spatter(40.0, 1_200.0);
        assert_eq!(
            m.disturbance(),
            Some(DepthDisturbance {
                amp_um: 40.0,
                freq_hz: 1_200.0
            })
        );
        let mut moved = 0usize;
        for _ in 0..200 {
            let a = m.advance_with_input(650.0, 175.0);
            let b = twin.advance_with_input(650.0, 175.0);
            assert_eq!(a, b, "the excursion must be deterministic");
            let d = m.true_depth_um();
            assert!(
                (d - m.map_depth_um()).abs() <= 40.0 + 1e-9,
                "the excursion is bounded by amp_um: {d}"
            );
            if (d - m.map_depth_um()).abs() > 1.0 {
                moved += 1;
            }
        }
        assert!(
            moved > 20,
            "the spatter must actually move the depth: {moved}/200 A-scans"
        );
        // It is the *depth* that moves, not the plant's map state: clear it and
        // the excursion is gone.
        m.set_spatter(0.0, 1_200.0);
        assert_eq!(m.disturbance(), None);
        assert_eq!(m.disturbance_um(1.0e-3, 250), 0.0);
        // Refused, not clamped: a NaN amplitude or a non-positive frequency.
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.set_spatter(-1.0, 100.0)
        }))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.set_spatter(1.0, 0.0)
        }))
        .is_err());
    }

    #[test]
    fn the_legacy_advance_ignores_the_new_amplitudes() {
        // `advance()` is the browser demo's contract: the three new fields must
        // not touch it. Same seed, wildly different realism amplitudes, and the
        // legacy A-scans are identical sample for sample.
        let mut flat = legacy_cfg(7);
        flat.surface_amp = 0.0;
        flat.secondary_amp = 0.0;
        flat.detector_noise_amp = 0.0;
        let mut loud = legacy_cfg(7);
        loud.surface_amp = 1.0;
        loud.secondary_amp = 3.0;
        loud.detector_noise_amp = 100.0;
        let mut a = KeyholeModel::new(flat);
        let mut b = KeyholeModel::new(loud);
        for _ in 0..64 {
            assert_eq!(
                a.advance(),
                b.advance(),
                "advance() must not read the new fields"
            );
        }
        // The legacy shape itself is unchanged — clipped at zero, and with no
        // detector floor of its own: with no pedestal and no sample noise
        // exactly the negative half of the interferogram is clipped away, so a
        // quarter of the samples are zero. One detector-noise sample would
        // break that, which is the point.
        let mut quiet = legacy_cfg(9);
        quiet.dc_level = 0.0;
        quiet.noise_amp = 0.0;
        quiet.detector_noise_amp = 1_000.0;
        let scan = KeyholeModel::new(quiet).advance();
        assert_eq!(scan.len(), SPEC_BINS);
        assert!(
            scan.iter().all(|v| *v >= 0.0),
            "the legacy recipe is clipped at zero"
        );
        let zeros = scan.iter().filter(|v| **v == 0.0).count();
        assert!(
            zeros > SPEC_BINS / 4,
            "the legacy path clips and reads no detector noise: {zeros} zeros"
        );
        // And a *reactive* model built from the same recipe does read them.
        let mut reactive = KeyholeModel::reactive(recipe(0.25, 0.15, 2.0), Sources::load(), 256);
        reactive.set_joint(450.0, 300.0);
        let scan = reactive.advance_with_input(650.0, 175.0);
        let mean = scan.iter().copied().sum::<f32>() / scan.len() as f32;
        assert!(
            (mean - 0.25 * 120.0).abs() < 5.0,
            "the reactive path reads surface_amp: {mean}"
        );
    }

    #[test]
    fn old_recipes_parse_and_keep_their_defaults() {
        // A recipe written before the three fields existed: it parses, and the
        // amplitudes land on the documented model choices (never on zero, which
        // would silently switch the realism off).
        let cfg: SimConfig = serde_json::from_str(
            r#"{"seed":1,"noise_amp":0.0,"dc_level":0.0,"peak_amp":1.0,
                "peak_width_bins":4.0,"depth0_bins":300.0,"osc_amp_bins":10.0,
                "osc_hz":120.0,"defects":[]}"#,
        )
        .unwrap();
        assert_eq!(cfg.surface_amp, DEFAULT_SURFACE_AMP);
        assert_eq!(cfg.secondary_amp, DEFAULT_SECONDARY_AMP);
        assert_eq!(cfg.detector_noise_amp, DEFAULT_DETECTOR_NOISE_AMP);
        assert!(
            cfg.detector_noise_amp > 0.0,
            "the detector floor is on by default"
        );
        // ... and it survives a round trip through JSON with the same values.
        let back: SimConfig = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.surface_amp, cfg.surface_amp);
        assert_eq!(back.secondary_amp, cfg.secondary_amp);
        assert_eq!(back.detector_noise_amp, cfg.detector_noise_amp);
    }
}
