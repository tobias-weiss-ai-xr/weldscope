//! A simulated welding machine: every error source between a commanded power
//! and a reported depth, kept **separated** so each one can be switched on
//! alone, measured alone and blamed alone.
//!
//! **Synthetic, model-level, not calibrated, and no predicted weld
//! penetration.** Nothing in this module is hardware, nothing is a weld
//! recipe, and no number here was fitted to a cross-section or to a sensor:
//! there is no measured machine behind it. Every error term below is a
//! **model choice** with a round, documented amplitude that a scenario file
//! carries and labels. The machine exists so a run can say *which* imperfection
//! moved a depth, not *how much* a real cell would move it.
//!
//! # What is wrapped, and what is added
//!
//! ```text
//!            command_w (W)
//!                 │
//!                 v
//!        ┌─────────────────────┐   band +-20 %, step limit, ledger offset -30 W
//!        │      Actuator       │   first-order lag, tau = laser.step_response_s
//!        └──────────┬──────────┘
//!                   │ lagged delivered power
//!                   v
//!        ┌─────────────────────┐   power drift      (+ W, and + W/s over the seam)
//!        │   MachineError      │   speed error      (fraction of the seam's speed)
//!        │  (this module)      │   tracking offset  (µm off the keyhole -> gain)
//!        │                     │   defocus          (µm -> wider reflectors)
//!        │                     │   spatter          (µm at Hz, a depth excursion)
//!        └──────────┬──────────┘
//!                   │ delivered W, true mm/s, optics
//!                   v
//!        ┌─────────────────────┐   d_ss = k P^(1/4) (v/v_anchor)^-1, two-time-constant ODE
//!        │     KeyholeModel    │   A-scan = IFFT(depth-domain reflectors) x gain
//!        └──────────┬──────────┘
//!                   │ true depth (µm)
//!                   v
//!              calibration bias (+ µm, on the *reported* number only)
//!                   │
//!                   v
//!             MachineSample
//! ```
//!
//! The split is the point. A **laser** error (power drift) enters the seam and
//! therefore changes the *true* depth. A **stage** error (travel speed) enters
//! the seam too, through the energy per millimetre. An **optics** error
//! (tracking offset, defocus) does not touch the weld at all: it only changes
//! what the OCT chain can see of it. A **measurement** error (calibration bias)
//! touches neither: it moves the reported number and leaves the physics alone.
//! Only the first two belong in an energy balance; putting all four into one
//! "error" scalar is what makes a twin unfalsifiable.
//!
//! # `advance(command_w)`, in order
//!
//! 1. [`Actuator::request`] — the laser clamps the ask to its band and step
//!    limit, and remembers whether it did ([`MachineSample::saturated`]).
//! 2. [`Actuator::step`] — one plant time step of the first-order lag.
//! 3. The machine's power drift and speed error are applied to what the laser
//!    delivers and to how fast the seam travels.
//! 4. The plant's optics are set: tracking offset, defocus and spatter.
//! 5. [`KeyholeModel::advance_with_input`] — the keyhole answers.
//! 6. The calibration bias is added to the reported depth, and to nothing else.
//!
//! # What this module is not
//!
//! * **Not calibrated.** No error amplitude was identified from data; the
//!   defaults are zero, and any non-zero value is a labelled scenario input.
//! * **Not a digital twin of a specific machine.** It is the *architecture* of
//!   one (state + error terms + a measurement path), with synthetic values.
//! * **Not ray tracing and not a measured optical constant**: see
//!   [`fresnel_absorbance`], which is a runtime Fresnel calculation the caller
//!   feeds its own `n`, `k` and angle.
//! * **No predicted weld penetration**, no validation, no hardware claim.

use num_complex::Complex64;
use serde::{Deserialize, Serialize};

use crate::{Actuator, KeyholeModel, SimConfig, Sources};

// ---------------------------------------------------------------------------
// The error sources
// ---------------------------------------------------------------------------

/// The machine's error sources, one field each, all zero by default.
///
/// Every field is a **model choice a scenario carries and labels**: none of
/// them was measured, identified or calibrated against a real machine, and the
/// module is **not calibrated**. Keeping them in separate fields is the whole
/// design — a run can switch one on and read its effect off
/// [`MachineSample`], and two error sources that act on different physics
/// (a power drift changes the weld, a calibration bias only changes the number
/// reported for it) can never hide inside one scalar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineError {
    /// **Power drift**: extra power the machine delivers on top of what the
    /// laser's own lag and ledger offset give, in W. Positive is hotter.
    /// Applied to the delivered power before the plant sees it, so it changes
    /// the *true* depth.
    #[serde(default)]
    pub power_drift_w: f64,
    /// **Power drift rate**: how fast [`MachineError::power_drift_w`] grows
    /// over the seam, in W/s (a laser that keeps warming up). Integrated once
    /// per A-scan; `0.0` holds the drift where the scenario put it.
    #[serde(default)]
    pub power_drift_rate_w_s: f64,
    /// **Speed error**: fractional error of the true travel speed against the
    /// programmed one (`+0.10` = the stage really moves 10 % faster). Faster is
    /// shallower, because the energy per millimetre falls. Must be `> -1`.
    #[serde(default)]
    pub speed_error_frac: f64,
    /// **Tracking / beam offset**: how far the measuring spot sits off the
    /// keyhole, in µm. Costs light, not weld: the return falls as
    /// [`crate::spot_overlap`] and is gone at one spot diameter.
    #[serde(default)]
    pub tracking_offset_um: f64,
    /// **Defocus**: focal offset of the measuring spot, in µm. Broadens every
    /// depth reflector by `defocus / depth_bin_um` bins. **A model choice**, not
    /// a measured point-spread function.
    #[serde(default)]
    pub defocus_um: f64,
    /// **Calibration bias**: what the reported depth is off by, in µm. Added to
    /// the measured number *after* the physics, so it moves the report and
    /// leaves the weld, the A-scan and the true depth untouched.
    #[serde(default)]
    pub calibration_bias_um: f64,
    /// **Spatter / instability amplitude**: half-amplitude of the deterministic
    /// keyhole depth excursion, in µm. `0.0` schedules none.
    #[serde(default)]
    pub spatter_amp_um: f64,
    /// **Spatter / instability frequency**: the oscillation of that excursion,
    /// in Hz. Must be positive when the amplitude is.
    #[serde(default)]
    pub spatter_freq_hz: f64,
}

impl MachineError {
    /// An ideal machine: every error source off.
    pub fn none() -> Self {
        MachineError {
            power_drift_w: 0.0,
            power_drift_rate_w_s: 0.0,
            speed_error_frac: 0.0,
            tracking_offset_um: 0.0,
            defocus_um: 0.0,
            calibration_bias_um: 0.0,
            spatter_amp_um: 0.0,
            spatter_freq_hz: 0.0,
        }
    }

    /// Whether every error source is off (an ideal machine).
    pub fn is_ideal(&self) -> bool {
        *self == Self::none()
    }

    /// Refuse an error set the model cannot carry, naming the field.
    ///
    /// Fail-closed, like the rest of `sim`: a non-finite amplitude, a speed
    /// error that would stop or reverse the seam, a negative spatter
    /// amplitude, a spatter frequency that is missing or a negative defocus
    /// panic here rather than propagating a NaN into the plant.
    pub fn validate(&self) {
        assert!(
            self.power_drift_w.is_finite(),
            "power_drift_w must be finite, got {}",
            self.power_drift_w
        );
        assert!(
            self.power_drift_rate_w_s.is_finite(),
            "power_drift_rate_w_s must be finite, got {}",
            self.power_drift_rate_w_s
        );
        assert!(
            self.speed_error_frac.is_finite() && self.speed_error_frac > -1.0,
            "speed_error_frac must be finite and > -1 (the seam cannot stand still), got {}",
            self.speed_error_frac
        );
        assert!(
            self.tracking_offset_um.is_finite(),
            "tracking_offset_um must be finite, got {}",
            self.tracking_offset_um
        );
        assert!(
            self.defocus_um.is_finite() && self.defocus_um >= 0.0,
            "defocus_um must be finite and non-negative, got {}",
            self.defocus_um
        );
        assert!(
            self.calibration_bias_um.is_finite(),
            "calibration_bias_um must be finite, got {}",
            self.calibration_bias_um
        );
        assert!(
            self.spatter_amp_um.is_finite() && self.spatter_amp_um >= 0.0,
            "spatter_amp_um must be finite and non-negative, got {}",
            self.spatter_amp_um
        );
        assert!(
            self.spatter_freq_hz.is_finite() && self.spatter_freq_hz >= 0.0,
            "spatter_freq_hz must be finite and non-negative, got {}",
            self.spatter_freq_hz
        );
        assert!(
            self.spatter_amp_um == 0.0 || self.spatter_freq_hz > 0.0,
            "a spatter excursion needs a positive frequency, got {} Hz",
            self.spatter_freq_hz
        );
    }

    /// Set the power drift, in W (validated).
    pub fn with_power_drift_w(mut self, w: f64) -> Self {
        self.power_drift_w = w;
        self.validate();
        self
    }

    /// Set the power drift rate, in W/s (validated).
    pub fn with_power_drift_rate_w_s(mut self, w_s: f64) -> Self {
        self.power_drift_rate_w_s = w_s;
        self.validate();
        self
    }

    /// Set the fractional travel-speed error (validated).
    pub fn with_speed_error_frac(mut self, frac: f64) -> Self {
        self.speed_error_frac = frac;
        self.validate();
        self
    }

    /// Set the tracking / beam offset, in µm (validated).
    pub fn with_tracking_offset_um(mut self, um: f64) -> Self {
        self.tracking_offset_um = um;
        self.validate();
        self
    }

    /// Set the focal offset, in µm (validated).
    pub fn with_defocus_um(mut self, um: f64) -> Self {
        self.defocus_um = um;
        self.validate();
        self
    }

    /// Set the calibration bias, in µm (validated).
    pub fn with_calibration_bias_um(mut self, um: f64) -> Self {
        self.calibration_bias_um = um;
        self.validate();
        self
    }

    /// Set the spatter / instability excursion (validated).
    pub fn with_spatter(mut self, amp_um: f64, freq_hz: f64) -> Self {
        self.spatter_amp_um = amp_um;
        self.spatter_freq_hz = freq_hz;
        self.validate();
        self
    }
}

impl Default for MachineError {
    fn default() -> Self {
        Self::none()
    }
}

// ---------------------------------------------------------------------------
// One A-scan of the machine
// ---------------------------------------------------------------------------

/// What one `advance` produced: the command, what the machine actually
/// delivered, the true depth, the depth it *reports*, whether the laser
/// clipped the ask, and every error source that was active.
///
/// The two depths are deliberately both here. [`MachineSample::true_depth_um`]
/// is the keyhole's; [`MachineSample::measured_depth_um`] is what a report
/// would print, i.e. the true depth plus the calibration bias. Their difference
/// is the measurement error and nothing else.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MachineSample {
    /// A-scan number of this sample, 0-based.
    pub frame: u64,
    /// Simulated time of this A-scan, in s.
    pub t_s: f64,
    /// The power that was asked for, in W.
    pub requested_w: f64,
    /// The command the laser accepted after its band and step clamps, in W.
    pub command_w: f64,
    /// What the machine actually delivered, in W: the lagged command, the
    /// laser's own ledger offset and the machine's power drift, never negative.
    pub delivered_w: f64,
    /// How fast the seam really travelled, in mm/s (the programmed speed times
    /// `1 + speed_error_frac`).
    pub speed_mm_s: f64,
    /// The keyhole's true depth, in µm, including a scheduled spatter
    /// excursion. No error term that acts on the measurement is in here.
    pub true_depth_um: f64,
    /// The depth the machine reports, in µm: the true depth plus the
    /// calibration bias, never negative.
    pub measured_depth_um: f64,
    /// Whether the laser clipped this request (band or step limit).
    pub saturated: bool,
    /// Whether the steady-state map asked for more depth than the joint has.
    pub blow_through: bool,
    /// Peak temperature at the probe, in °C (the plant's own thermal state).
    pub peak_temp_c: f64,
    /// How much keyhole light came back: `1.0` with the spot on the keyhole,
    /// `0.0` at one spot diameter of tracking offset. A report that reads a
    /// dark A-scan as a depth is reading noise.
    pub measurement_gain: f32,
    /// **Error field**: the power drift that was applied, in W.
    pub power_drift_w: f64,
    /// **Error field**: the power drift rate that is being integrated, in W/s.
    pub power_drift_rate_w_s: f64,
    /// **Error field**: the fractional travel-speed error that was applied.
    pub speed_error_frac: f64,
    /// **Error field**: the tracking offset that cost the return, in µm.
    pub tracking_offset_um: f64,
    /// **Error field**: the focal offset that broadened the reflectors, in µm.
    pub defocus_um: f64,
    /// **Error field**: the calibration bias in the reported depth, in µm.
    pub calibration_bias_um: f64,
    /// **Error field**: the spatter excursion's half-amplitude, in µm.
    pub spatter_amp_um: f64,
    /// **Error field**: the spatter excursion's frequency, in Hz.
    pub spatter_freq_hz: f64,
}

impl MachineSample {
    /// The report's depth error: measured minus true, in µm. With no
    /// calibration bias this is exactly `0.0`, however wrong the machine is —
    /// which is the point of separating the sources.
    pub fn depth_error_um(&self) -> f64 {
        self.measured_depth_um - self.true_depth_um
    }

    /// Whether the measuring spot was on the keyhole at all.
    pub fn has_reading(&self) -> bool {
        self.measurement_gain > 0.0
    }
}

// ---------------------------------------------------------------------------
// The machine
// ---------------------------------------------------------------------------

/// A laser ([`Actuator`]) and a keyhole ([`KeyholeModel`]) with the machine's
/// error sources in between, producing one [`MachineSample`] per A-scan.
///
/// **Synthetic and not calibrated**: no error amplitude here was measured, the
/// default is an ideal machine, and the model predicts **no weld penetration**
/// — the depth comes from a three-anchor map, not from a fit (see
/// [`crate::PlantConstants`]).
pub struct WeldingMachine {
    errors: MachineError,
    /// The power drift as it stands *now*: `power_drift_w` plus everything
    /// `power_drift_rate_w_s` has integrated so far.
    drift_w: f64,
    actuator: Actuator,
    plant: KeyholeModel,
    /// The programmed travel speed, in mm/s. The machine's speed error scales
    /// it; the actuator does not carry a speed (a seam is welded at one speed).
    speed_mm_s: f64,
    frame: u64,
}

impl WeldingMachine {
    /// A machine welding the joint `joint_um` = `(top_um, bottom_um)` with a
    /// laser at the operating point `base_power_w`, travelling at
    /// `speed_mm_s`, its plant emitting `spectrum_bins` samples per A-scan.
    ///
    /// Ideal (no error source) until [`WeldingMachine::with_errors`] says
    /// otherwise. The recipe must carry a `physics` block — without
    /// `depth_bin_um` there is no length scale to weld in, and the plant says
    /// so rather than guessing one.
    pub fn new(
        cfg: SimConfig,
        base_power_w: f64,
        speed_mm_s: f64,
        joint_um: (f64, f64),
        spectrum_bins: usize,
        sources: &Sources,
    ) -> Self {
        assert!(
            speed_mm_s.is_finite() && speed_mm_s > 0.0,
            "the machine needs a positive travel speed in mm/s, got {speed_mm_s}"
        );
        let mut plant = KeyholeModel::reactive(cfg, sources, spectrum_bins);
        plant.set_joint(joint_um.0, joint_um.1);
        WeldingMachine {
            errors: MachineError::none(),
            drift_w: 0.0,
            actuator: Actuator::new(base_power_w, sources),
            plant,
            speed_mm_s,
            frame: 0,
        }
    }

    /// Give the machine its error sources (validated). The power drift starts
    /// at [`MachineError::power_drift_w`] and integrates its rate from here.
    pub fn with_errors(mut self, errors: MachineError) -> Self {
        self.set_errors(errors);
        self
    }

    /// Replace the error sources mid-seam (validated).
    pub fn set_errors(&mut self, errors: MachineError) {
        errors.validate();
        self.drift_w = errors.power_drift_w;
        self.errors = errors;
    }

    /// The error sources in force.
    pub fn errors(&self) -> &MachineError {
        &self.errors
    }

    /// The laser, for a caller that wants its band or its own offset.
    pub fn actuator(&self) -> &Actuator {
        &self.actuator
    }

    /// The laser, mutable (a caller re-basing it mid-seam).
    pub fn actuator_mut(&mut self) -> &mut Actuator {
        &mut self.actuator
    }

    /// The keyhole plant, for a caller that wants its map or its true depth.
    pub fn plant(&self) -> &KeyholeModel {
        &self.plant
    }

    /// The keyhole plant, mutable (a caller welding another joint).
    pub fn plant_mut(&mut self) -> &mut KeyholeModel {
        &mut self.plant
    }

    /// The programmed travel speed, in mm/s.
    pub fn speed_mm_s(&self) -> f64 {
        self.speed_mm_s
    }

    /// The power drift in force right now, in W (offset plus integrated rate).
    pub fn power_drift_w(&self) -> f64 {
        self.drift_w
    }

    /// Seconds per A-scan: the plant's own time step.
    pub fn dt_s(&self) -> f64 {
        self.plant.dt_s()
    }

    /// A-scans produced so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Ask for `command_w` and take one A-scan, in the order the module docs
    /// spell out: request → lag → machine errors → optics → plant → bias.
    ///
    /// A non-finite request is refused by the actuator; a request outside the
    /// laser's band is clipped and reported as
    /// [`MachineSample::saturated`], never silently.
    pub fn advance(&mut self, command_w: f64) -> MachineSample {
        self.step(command_w).0
    }

    /// [`WeldingMachine::advance`], also returning the A-scan the plant
    /// emitted (one signed interferogram, `spectrum_bins` samples).
    pub fn advance_with_scan(&mut self, command_w: f64) -> (MachineSample, Vec<f32>) {
        self.step(command_w)
    }

    fn step(&mut self, command_w: f64) -> (MachineSample, Vec<f32>) {
        let dt = self.plant.dt_s();
        // 1. The laser clamps the ask to its band and step limit ...
        let accepted = self.actuator.request(command_w);
        // 2. ... and answers on its own time.
        let lagged_w = self.actuator.step(dt);
        // 3. The machine's errors: what the seam really gets.
        let delivered_w = (lagged_w + self.drift_w).max(0.0);
        let speed_mm_s =
            (self.speed_mm_s * (1.0 + self.errors.speed_error_frac)).max(f64::MIN_POSITIVE);
        // 4. What the optics can see of it. Tracking costs light, not weld.
        let gain = self
            .plant
            .set_beam_offset_um(self.errors.tracking_offset_um);
        self.plant.set_defocus_um(self.errors.defocus_um);
        self.apply_spatter();
        // 5. The keyhole answers.
        let scan = self.plant.advance_with_input(delivered_w, speed_mm_s);
        // 6. The reported depth, biased by the calibration and by nothing else.
        let true_depth_um = self.plant.true_depth_um();
        let measured_depth_um = (true_depth_um + self.errors.calibration_bias_um).max(0.0);
        // The drift integrates *after* it was applied, so the first sample
        // carries the offset a scenario asked for and nothing more.
        self.drift_w += self.errors.power_drift_rate_w_s * dt;
        self.frame += 1;
        let sample = MachineSample {
            frame: self.frame - 1,
            t_s: self.plant.time_s() - dt,
            requested_w: command_w,
            command_w: accepted,
            delivered_w,
            speed_mm_s,
            true_depth_um,
            measured_depth_um,
            saturated: self.actuator.saturated(),
            blow_through: self.plant.blow_through(),
            peak_temp_c: self.plant.peak_temp_c(),
            measurement_gain: gain,
            power_drift_w: self.drift_w - self.errors.power_drift_rate_w_s * dt,
            power_drift_rate_w_s: self.errors.power_drift_rate_w_s,
            speed_error_frac: self.errors.speed_error_frac,
            tracking_offset_um: self.errors.tracking_offset_um,
            defocus_um: self.errors.defocus_um,
            calibration_bias_um: self.errors.calibration_bias_um,
            spatter_amp_um: self.errors.spatter_amp_um,
            spatter_freq_hz: self.errors.spatter_freq_hz,
        };
        (sample, scan)
    }

    /// Schedule (or clear) the plant's spatter excursion. The plant refuses a
    /// zero frequency, so an idle machine clears the excursion with a zero
    /// amplitude instead of asking for `0 Hz`.
    fn apply_spatter(&mut self) {
        if self.errors.spatter_amp_um > 0.0 {
            self.plant
                .set_spatter(self.errors.spatter_amp_um, self.errors.spatter_freq_hz);
        } else if self.plant.disturbance().is_some() {
            self.plant.set_spatter(0.0, 1.0);
        }
    }
}

// ---------------------------------------------------------------------------
// A runtime optical helper
// ---------------------------------------------------------------------------

/// Fresnel absorptance of a surface with complex refractive index `n + ik` at
/// the incidence angle `theta_rad`, for unpolarised light:
/// `A = 1 - (|r_s|^2 + |r_p|^2) / 2`.
///
/// **A runtime optical model, and nothing more.** It is evaluated from the
/// `n` and `k` the *caller* passes: this module ships no optical constants, it
/// does not ray-trace a keyhole (no multiple reflections, no plume, no angle
/// resampling), and it is **not calibrated** against any measured
/// absorptivity. At normal incidence it reduces to the textbook
/// `1 - |(m - 1) / (m + 1)|^2`, which is the only case the module asserts a
/// number for.
///
/// The caller owns the provenance of `n` and `k`: a handbook figure is a
/// labelled assumption, not a measurement of the alloy in this joint. The
/// ledger's own `laser.absorptivity_*` entries stay what they are (folded-in
/// effective absorptivities, `assumption`); this helper exists so a scenario
/// can *derive* a coupling factor instead of inventing one.
///
/// **What `1 - R` is, exactly.** It is the fraction of the incident power that
/// is *not reflected*. For an absorbing surface (`k > 0`) the transmitted wave
/// decays inside the metal, so that fraction is the absorbed power — the
/// absorptance the name promises. For a lossless surface (`k = 0`) it is
/// *transmitted*, not absorbed: `fresnel_absorbance(1.0, 0.0, 0.0) == 1.0` is
/// vacuum, which absorbs nothing at all. The helper computes the coupling, and
/// the caller decides whether the coupled power is absorbed or passed through.
///
/// ```text
/// m       = n + i k                       (passive: k >= 0)
/// sin(t)  = sin(theta) / m                (Snell, complex)
/// cos(t)  = sqrt(1 - sin(t)^2)            (branch with Im >= 0: the transmitted
///                                         wave must decay, never grow)
/// r_s     = (cos theta - m cos t) / (cos theta + m cos t)
/// r_p     = (m cos theta - cos t) / (m cos theta + cos t)
/// A       = 1 - (|r_s|^2 + |r_p|^2) / 2   in [0, 1]
/// ```
///
/// Panics when `n` is not finite or not positive, when `k` is negative or not
/// finite, or when `theta_rad` is outside `[0, π/2)` — a non-physical input is
/// refused, not clipped into a plausible-looking number.
///
/// ```
/// // Normal incidence is the closed form: A = 1 - |(m - 1) / (m + 1)|^2.
/// let a = sim::fresnel_absorbance(0.27, 3.40, 0.0);
/// let m = (0.27f64, 3.40f64);
/// let r2 = ((m.0 - 1.0).powi(2) + m.1.powi(2)) / ((m.0 + 1.0).powi(2) + m.1.powi(2));
/// assert!((a - (1.0 - r2)).abs() < 1e-12);
/// assert!((0.0..=1.0).contains(&a));
/// // With k = 0 nothing is absorbed: the non-reflected part is transmitted.
/// assert!((sim::fresnel_absorbance(1.0, 0.0, 0.0) - 1.0).abs() < 1e-12); // vacuum
/// assert!((sim::fresnel_absorbance(1.5, 0.0, 0.0) - 0.96).abs() < 1e-12); // glass
/// // And the answer is finite and bounded at every angle.
/// for deg in [0.0f64, 30.0, 60.0, 89.0] {
///     let a = sim::fresnel_absorbance(0.27, 3.40, deg.to_radians());
///     assert!(a.is_finite() && (0.0..=1.0).contains(&a), "A({deg} deg) = {a}");
/// }
/// ```
pub fn fresnel_absorbance(n: f64, k: f64, theta_rad: f64) -> f64 {
    assert!(
        n.is_finite() && n > 0.0,
        "fresnel_absorbance needs a finite, positive n, got {n}"
    );
    assert!(
        k.is_finite() && k >= 0.0,
        "fresnel_absorbance needs a finite, non-negative k (a passive surface), got {k}"
    );
    assert!(
        theta_rad.is_finite() && (0.0..std::f64::consts::FRAC_PI_2).contains(&theta_rad),
        "fresnel_absorbance needs an incidence angle in [0, pi/2), got {theta_rad}"
    );
    let m = Complex64::new(n, k);
    let cos_i = Complex64::new(theta_rad.cos(), 0.0);
    let sin_t = Complex64::new(theta_rad.sin(), 0.0) / m;
    let mut cos_t = Complex64::new(1.0, 0.0) - sin_t * sin_t;
    cos_t = cos_t.sqrt();
    // The passive branch: the transmitted wave decays into the metal.
    if cos_t.im < 0.0 {
        cos_t = -cos_t;
    }
    let r_s = (cos_i - m * cos_t) / (cos_i + m * cos_t);
    let r_p = (m * cos_i - cos_t) / (m * cos_i + cos_t);
    let reflectance = 0.5 * (r_s.norm_sqr() + r_p.norm_sqr());
    (1.0 - reflectance).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Physics;

    /// A recipe with a length scale and a **slow** time base (2 kHz), so the
    /// laser's 24 ms lag settles in ~100 A-scans instead of ~30 000: the
    /// machine's behaviour depends on the time base, not on how many samples
    /// the test needs to watch it settle.
    fn recipe() -> SimConfig {
        SimConfig {
            seed: 7,
            noise_amp: 0.0,
            dc_level: 0.0,
            peak_amp: 120.0,
            peak_width_bins: 5.333,
            depth0_bins: 400.0,
            osc_amp_bins: 0.0,
            osc_hz: 120.0,
            defects: vec![],
            surface_amp: 0.25,
            secondary_amp: 0.15,
            detector_noise_amp: 2.0,
            physics: Some(Physics {
                name: "test sensor".to_string(),
                source: "a test recipe, not a datasheet".to_string(),
                ascan_rate_hz: 2_000.0,
                axial_resolution_um: 12.0,
                depth_range_mm: [0.0, 1.024],
                wavelength_nm: [820.0, 860.0],
                depth_bin_um: 8.0,
            }),
        }
    }

    const JOINT: (f64, f64) = (450.0, 300.0);
    const BASE_W: f64 = 650.0;
    const SPEED: f64 = 175.0;
    /// Enough A-scans for the laser's lag to settle at 2 kHz (24 ms tau).
    const SETTLE: usize = 400;

    fn machine(errors: MachineError) -> WeldingMachine {
        WeldingMachine::new(recipe(), BASE_W, SPEED, JOINT, 256, Sources::load())
            .with_errors(errors)
    }

    fn run(m: &mut WeldingMachine, command_w: f64, frames: usize) -> MachineSample {
        let mut last = None;
        for _ in 0..frames {
            last = Some(m.advance(command_w));
        }
        last.expect("at least one frame")
    }

    /// The depth a machine settles to at a constant command.
    fn settled(errors: MachineError, command_w: f64) -> MachineSample {
        let mut m = machine(errors);
        let s = run(&mut m, command_w, SETTLE);
        // It really is settled: the next 50 A-scans do not move the depth.
        let t = run(&mut m, command_w, 50);
        assert!(
            (t.true_depth_um - s.true_depth_um).abs() < 1e-6,
            "not settled: {} -> {}",
            s.true_depth_um,
            t.true_depth_um
        );
        t
    }

    // ---- the machine itself ----

    #[test]
    fn an_ideal_machine_is_the_bare_actuator_and_plant() {
        // With every error source off, the machine adds nothing: the delivered
        // power is the laser's own and the reported depth is the true one.
        let mut m = machine(MachineError::none());
        let s = run(&mut m, BASE_W, SETTLE);
        assert!((s.delivered_w - m.actuator().delivered_w()).abs() < 1e-9);
        assert!((s.speed_mm_s - SPEED).abs() < 1e-12);
        assert_eq!(s.depth_error_um(), 0.0, "no bias, no reported error");
        assert!(
            (s.measurement_gain - 1.0).abs() < 1e-6,
            "the spot is on the keyhole"
        );
        assert!(!s.saturated, "the base power is inside the band");
        assert_eq!(s.frame, (SETTLE - 1) as u64);
        // ... and the sample's error fields are all exactly zero.
        for v in [
            s.power_drift_w,
            s.power_drift_rate_w_s,
            s.speed_error_frac,
            s.tracking_offset_um,
            s.defocus_um,
            s.calibration_bias_um,
            s.spatter_amp_um,
            s.spatter_freq_hz,
        ] {
            assert_eq!(v, 0.0, "an ideal machine carries no error field");
        }
        assert!(MachineError::none().is_ideal());
    }

    #[test]
    fn the_machine_is_the_actuator_and_the_plant_in_sequence() {
        // The same command into a bare actuator + plant must give the same
        // delivered power and the same true depth: the machine wraps, it does
        // not replace.
        let sources = Sources::load();
        let mut bare_actuator = Actuator::new(BASE_W, sources);
        let mut bare_plant = KeyholeModel::reactive(recipe(), sources, 256);
        bare_plant.set_joint(JOINT.0, JOINT.1);
        let mut m = machine(MachineError::none());
        let dt = m.dt_s();
        for _ in 0..SETTLE {
            let s = m.advance(700.0);
            let accepted = bare_actuator.request(700.0);
            let lagged = bare_actuator.step(dt);
            let _ = bare_plant.advance_with_input(lagged, SPEED);
            assert!((s.command_w - accepted).abs() < 1e-9);
            assert!((s.delivered_w - lagged).abs() < 1e-9);
            assert!((s.true_depth_um - bare_plant.true_depth_um()).abs() < 1e-9);
        }
    }

    // ---- power drift ----

    #[test]
    fn power_drift_changes_the_delivered_power_and_the_depth() {
        let base = settled(MachineError::none(), BASE_W);
        let hot = settled(MachineError::none().with_power_drift_w(100.0), BASE_W);
        let cold = settled(MachineError::none().with_power_drift_w(-100.0), BASE_W);
        // Delivered power: exactly the drift, on top of the laser's own offset.
        assert!((hot.delivered_w - base.delivered_w - 100.0).abs() < 1e-6);
        assert!((cold.delivered_w - base.delivered_w + 100.0).abs() < 1e-6);
        // The depth follows the quarter-power map, so it moves too ...
        assert!(
            hot.true_depth_um > base.true_depth_um,
            "+100 W must deepen: {} -> {}",
            base.true_depth_um,
            hot.true_depth_um
        );
        assert!(
            cold.true_depth_um < base.true_depth_um,
            "-100 W must shallow"
        );
        // ... but by far less than the drift, because d ~ P^(1/4).
        assert!(
            (hot.true_depth_um - base.true_depth_um).abs() < 100.0,
            "a quarter-power map cannot move a depth by the drift itself"
        );
        // The sample carries the error that moved it.
        assert!((hot.power_drift_w - 100.0).abs() < 1e-9);
        assert_eq!(hot.depth_error_um(), 0.0, "a power drift is not a bias");
    }

    #[test]
    fn a_drifting_laser_keeps_drifting() {
        // The rate integrates: later samples deliver more than earlier ones,
        // and the depth follows while the reported error stays zero.
        let mut m = machine(MachineError::none().with_power_drift_rate_w_s(200.0));
        let first = run(&mut m, BASE_W, SETTLE);
        let later = run(&mut m, BASE_W, SETTLE);
        assert!(
            later.power_drift_w > first.power_drift_w,
            "the drift must grow: {} -> {}",
            first.power_drift_w,
            later.power_drift_w
        );
        assert!(later.delivered_w > first.delivered_w);
        assert!(later.true_depth_um > first.true_depth_um);
        assert_eq!(later.depth_error_um(), 0.0);
    }

    // ---- travel speed ----

    #[test]
    fn a_speed_error_changes_the_travel_speed_and_the_depth() {
        let nominal = settled(MachineError::none(), BASE_W);
        let fast = settled(MachineError::none().with_speed_error_frac(0.10), BASE_W);
        let slow = settled(MachineError::none().with_speed_error_frac(-0.10), BASE_W);
        assert!(
            (fast.speed_mm_s - SPEED * 1.10).abs() < 1e-9,
            "speed_error_frac"
        );
        assert!((slow.speed_mm_s - SPEED * 0.90).abs() < 1e-9);
        // The laser delivers the same power in all three ...
        assert!((fast.delivered_w - nominal.delivered_w).abs() < 1e-9);
        // ... but the energy per millimetre differs, so the depth does.
        assert!(
            fast.true_depth_um < nominal.true_depth_um,
            "faster is shallower: {} vs {}",
            fast.true_depth_um,
            nominal.true_depth_um
        );
        assert!(
            slow.true_depth_um > nominal.true_depth_um,
            "slower is deeper"
        );
        // The delivered power does not depend on the speed error: they are
        // separated sources, not one scalar.
        assert!((fast.power_drift_w - 0.0).abs() < 1e-12);
    }

    // ---- tracking ----

    #[test]
    fn a_tracking_offset_costs_the_measurement_not_the_weld() {
        let on = settled(MachineError::none(), BASE_W);
        let half = settled(MachineError::none().with_tracking_offset_um(17.0), BASE_W);
        let off = settled(MachineError::none().with_tracking_offset_um(34.0), BASE_W);
        // The measurement gain: full, three quarters at half a spot, dark at
        // one spot diameter (the ledger's 34 µm spot).
        assert!((on.measurement_gain - 1.0).abs() < 1e-6);
        assert!(
            (half.measurement_gain - 0.75).abs() < 1e-5,
            "half a spot keeps 75 %"
        );
        assert_eq!(off.measurement_gain, 0.0, "one spot diameter is dark");
        assert!(!off.has_reading());
        // The weld is untouched: the tracking error is an optics error, and the
        // true depth — plus the reported one — must not move.
        assert!((half.true_depth_um - on.true_depth_um).abs() < 1e-9);
        assert!((off.true_depth_um - on.true_depth_um).abs() < 1e-9);
        assert!((off.measured_depth_um - on.measured_depth_um).abs() < 1e-9);
        assert_eq!(off.depth_error_um(), 0.0);
        // A negative offset is the same miss as its absolute value.
        let neg = settled(MachineError::none().with_tracking_offset_um(-17.0), BASE_W);
        assert!((neg.measurement_gain - half.measurement_gain).abs() < 1e-6);
    }

    #[test]
    fn a_defocused_spot_broadens_the_reflectors_only() {
        let focused = settled(MachineError::none(), BASE_W);
        let blurred = settled(MachineError::none().with_defocus_um(20.0), BASE_W);
        // 20 um / 8 um per bin = 2.5 bins of extra width, on the plant.
        assert_eq!(focused.defocus_um, 0.0);
        assert_eq!(blurred.defocus_um, 20.0);
        assert!(
            (blurred.measurement_gain - 1.0).abs() < 1e-6,
            "defocus is not a miss"
        );
        assert!((blurred.true_depth_um - focused.true_depth_um).abs() < 1e-9);
        // And the A-scan is still emitted, at the recipe's length.
        let mut m = machine(MachineError::none().with_defocus_um(20.0));
        let (_, scan) = m.advance_with_scan(BASE_W);
        assert_eq!(scan.len(), 256);
        assert!(scan.iter().all(|v| v.is_finite()));
    }

    // ---- calibration bias ----

    #[test]
    fn a_calibration_bias_shifts_the_measured_depth_and_nothing_else() {
        let honest = settled(MachineError::none(), BASE_W);
        let biased = settled(MachineError::none().with_calibration_bias_um(25.0), BASE_W);
        let negative = settled(MachineError::none().with_calibration_bias_um(-25.0), BASE_W);
        // Exactly the bias, on the report only.
        assert!((biased.measured_depth_um - honest.measured_depth_um - 25.0).abs() < 1e-9);
        assert!((negative.measured_depth_um - honest.measured_depth_um + 25.0).abs() < 1e-9);
        assert!((biased.depth_error_um() - 25.0).abs() < 1e-9);
        assert!((negative.depth_error_um() + 25.0).abs() < 1e-9);
        // The physics is identical: same true depth, same power, same speed,
        // same gain, same temperature.
        assert!((biased.true_depth_um - honest.true_depth_um).abs() < 1e-9);
        assert!((biased.delivered_w - honest.delivered_w).abs() < 1e-9);
        assert!((biased.speed_mm_s - honest.speed_mm_s).abs() < 1e-9);
        assert!((biased.measurement_gain - honest.measurement_gain).abs() < 1e-9);
        assert!((biased.peak_temp_c - honest.peak_temp_c).abs() < 1e-9);
    }

    // ---- spatter ----

    #[test]
    fn spatter_moves_the_true_depth_and_the_report_with_it() {
        let calm = settled(MachineError::none(), BASE_W);
        let mut m = machine(MachineError::none().with_spatter(30.0, 500.0));
        // The excursion oscillates, so trace it: the amplitude must show up in
        // the spread of the true depth, not in its mean.
        let (mut lo, mut hi, mut sum) = (f64::MAX, f64::MIN, 0.0);
        const N: usize = 400;
        for _ in 0..N {
            let s = m.advance(BASE_W);
            lo = lo.min(s.true_depth_um);
            hi = hi.max(s.true_depth_um);
            sum += s.true_depth_um;
        }
        let mean = sum / N as f64;
        assert!(
            hi - lo > 1.0,
            "spatter must move the depth: spread {}",
            hi - lo
        );
        assert!(
            (mean - calm.true_depth_um).abs() < 20.0,
            "the excursion is zero-mean: mean {mean} vs {}",
            calm.true_depth_um
        );
        // The report follows the true depth, because a bias is a separate term.
        let s = m.advance(BASE_W);
        assert_eq!(s.depth_error_um(), 0.0);
        assert_eq!(s.spatter_amp_um, 30.0);
        assert_eq!(s.spatter_freq_hz, 500.0);
    }

    // ---- saturation ----

    #[test]
    fn a_request_outside_the_band_is_clipped_and_reported() {
        let mut m = machine(MachineError::none());
        let s = m.advance(5_000.0);
        assert!(s.saturated, "+20 % of base must report saturated");
        assert_eq!(s.requested_w, 5_000.0);
        assert_eq!(s.command_w, BASE_W * 1.20, "clipped to the band's ceiling");
        assert!(s.delivered_w <= BASE_W * 1.20 + 1e-9, "and never above it");
        // An in-band request is honoured untouched.
        let s = run(&mut m, BASE_W, 1);
        assert!(!s.saturated, "the base power is inside the band");
        assert!((s.command_w - BASE_W).abs() < 1e-9);
        // A non-finite request is refused rather than propagated.
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.advance(f64::NAN);
        }));
        assert!(err.is_err(), "a non-finite power request must be refused");
    }

    // ---- robustness ----

    #[test]
    fn machine_errors_stay_finite() {
        // Every error source on at once, at deliberately silly amplitudes, over
        // a long seam: the model may be meaningless, but it may not be NaN,
        // negative in a power or a speed, or out of the depth's range.
        let errors = MachineError::none()
            .with_power_drift_w(-200.0)
            .with_power_drift_rate_w_s(1_000.0)
            .with_speed_error_frac(0.50)
            .with_tracking_offset_um(500.0)
            .with_defocus_um(1_000.0)
            .with_calibration_bias_um(-1_000.0)
            .with_spatter(500.0, 5_000.0);
        let mut m = machine(errors);
        for _ in 0..2_000 {
            let s = m.advance(BASE_W);
            for (name, v) in [
                ("t_s", s.t_s),
                ("requested_w", s.requested_w),
                ("command_w", s.command_w),
                ("delivered_w", s.delivered_w),
                ("speed_mm_s", s.speed_mm_s),
                ("true_depth_um", s.true_depth_um),
                ("measured_depth_um", s.measured_depth_um),
                ("peak_temp_c", s.peak_temp_c),
                ("power_drift_w", s.power_drift_w),
                ("depth_error_um", s.depth_error_um()),
            ] {
                assert!(v.is_finite(), "{name} is not finite: {v}");
            }
            assert!(f64::from(s.measurement_gain).is_finite());
            assert!(
                s.delivered_w >= 0.0,
                "a power cannot be negative: {}",
                s.delivered_w
            );
            assert!(s.speed_mm_s > 0.0, "the seam cannot stand still");
            assert!(s.measured_depth_um >= 0.0, "the floor of the report");
            // The plant's own depth range still holds: the keyhole cannot be
            // shallower than one bin nor deeper than the profile can image.
            let max_um = 256.0 * 0.45 * 8.0;
            assert!(
                s.true_depth_um > 0.0 && s.true_depth_um < max_um,
                "true depth {} outside (0, {max_um})",
                s.true_depth_um
            );
        }
        // The reported error is the bias and nothing else, even here.
        let s = m.advance(BASE_W);
        assert!((s.depth_error_um() - (-1_000.0f64).max(-s.true_depth_um)).abs() < 1e-9);
    }

    #[test]
    fn an_impossible_error_set_is_refused() {
        // Each of these would put a NaN, a standing seam or a negative width
        // into the plant: refused with the field named, not clipped. They are
        // written as literals because the builders validate on the way in.
        type Case = (fn(MachineError) -> MachineError, &'static str);
        let cases: [Case; 11] = [
            (
                |e| MachineError {
                    power_drift_w: f64::NAN,
                    ..e
                },
                "power_drift_w",
            ),
            (
                |e| MachineError {
                    power_drift_rate_w_s: f64::INFINITY,
                    ..e
                },
                "power_drift_rate_w_s",
            ),
            (
                |e| MachineError {
                    speed_error_frac: -1.0,
                    ..e
                },
                "speed_error_frac",
            ),
            (
                |e| MachineError {
                    speed_error_frac: f64::NAN,
                    ..e
                },
                "speed_error_frac",
            ),
            (
                |e| MachineError {
                    tracking_offset_um: f64::NAN,
                    ..e
                },
                "tracking_offset_um",
            ),
            (
                |e| MachineError {
                    defocus_um: -1.0,
                    ..e
                },
                "defocus_um",
            ),
            (
                |e| MachineError {
                    defocus_um: f64::NAN,
                    ..e
                },
                "defocus_um",
            ),
            (
                |e| MachineError {
                    calibration_bias_um: f64::NAN,
                    ..e
                },
                "calibration_bias_um",
            ),
            (
                |e| MachineError {
                    spatter_amp_um: -1.0,
                    ..e
                },
                "spatter_amp_um",
            ),
            (
                |e| MachineError {
                    spatter_freq_hz: 0.0,
                    spatter_amp_um: 10.0,
                    ..e
                },
                "frequency",
            ),
            (
                |e| MachineError {
                    spatter_freq_hz: f64::NAN,
                    spatter_amp_um: 10.0,
                    ..e
                },
                "spatter_freq_hz",
            ),
        ];
        for (make, field) in cases {
            let e = make(MachineError::none());
            let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.validate()));
            let err = refused.expect_err(&format!("{e:?} must be refused"));
            let msg = err
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
                .to_lowercase();
            assert!(
                msg.contains(field),
                "{e:?}: the panic must name {field}, got '{msg}'"
            );
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    WeldingMachine::new(recipe(), BASE_W, SPEED, JOINT, 256, Sources::load())
                        .with_errors(e)
                }))
                .is_err(),
                "{e:?} must not build a machine"
            );
        }
        // And the builders refuse the same inputs, one field at a time.
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            MachineError::none().with_power_drift_w(f64::NAN)
        }))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            MachineError::none().with_spatter(10.0, 0.0)
        }))
        .is_err());
        // And the same machine refuses a seam with no speed.
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            WeldingMachine::new(recipe(), BASE_W, 0.0, JOINT, 256, Sources::load())
        }))
        .is_err());
        // Errors can be swapped mid-seam, and are re-validated.
        let mut m = machine(MachineError::none());
        run(&mut m, BASE_W, 10);
        m.set_errors(MachineError::none().with_calibration_bias_um(5.0));
        assert_eq!(m.errors().calibration_bias_um, 5.0);
        assert_eq!(m.advance(BASE_W).depth_error_um(), 5.0);
    }

    #[test]
    fn the_machine_needs_a_length_scale() {
        // The plant's own precondition, unchanged by the wrapper.
        let sources = Sources::load();
        let mut cfg = recipe();
        cfg.physics = None;
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            WeldingMachine::new(cfg, BASE_W, SPEED, JOINT, 256, sources)
        }));
        assert!(
            err.is_err(),
            "no physics block, no length scale, no machine"
        );
    }

    // ---- the optical helper ----

    #[test]
    fn fresnel_normal_incidence_is_the_closed_form() {
        for (n, k) in [(0.27, 3.40), (1.5, 0.0), (3.0, 4.0), (1.0, 0.0)] {
            let a = fresnel_absorbance(n, k, 0.0);
            let r2 = ((n - 1.0).powi(2) + k.powi(2)) / ((n + 1.0).powi(2) + k.powi(2));
            assert!((a - (1.0 - r2)).abs() < 1e-12, "A({n},{k}) = {a}");
        }
        // With k = 0 nothing is absorbed: the non-reflected part is transmitted.
        // Vacuum reflects nothing, so it couples everything; glass reflects
        // ((n - 1)/(n + 1))^2 = 4 %, so it couples 96 %.
        assert!((fresnel_absorbance(1.0, 0.0, 0.0) - 1.0).abs() < 1e-12);
        assert!((fresnel_absorbance(1.5, 0.0, 0.0) - 0.96).abs() < 1e-12);
        // A strongly absorbing metal still absorbs little: the ledger's ~5 %
        // effective copper absorptivity is the same order, which is all this
        // runtime model claims (it is not calibrated against it).
        let a = fresnel_absorbance(0.27, 3.40, 0.0);
        assert!(
            (0.0..=1.0).contains(&a),
            "absorbance must be a fraction: {a}"
        );
        assert!(a < 0.2, "a good NIR mirror absorbs little: {a}");
    }

    #[test]
    fn fresnel_absorbance_peaks_before_grazing_for_a_metal() {
        // Absorbance is a fraction at every angle, for any passive (n, k).
        for (n, k) in [(0.27, 3.40), (1.5, 0.0), (0.1, 20.0), (10.0, 0.5)] {
            for deg in [0.0f64, 10.0, 45.0, 75.0, 89.0, 89.9] {
                let a = fresnel_absorbance(n, k, deg.to_radians());
                assert!(
                    a.is_finite() && (0.0..=1.0).contains(&a),
                    "A({n},{k},{deg} deg) = {a}"
                );
            }
        }
        // An absorbing metal couples *better* away from normal incidence, up to
        // a maximum, and then reflects almost everything at grazing — the shape
        // every weld-pool absorptivity curve has. The angle of the maximum is
        // the model's, not a measurement's.
        let normal = fresnel_absorbance(0.27, 3.40, 0.0);
        let peak = fresnel_absorbance(0.27, 3.40, 70f64.to_radians());
        let grazing = fresnel_absorbance(0.27, 3.40, 89f64.to_radians());
        assert!(
            peak > normal,
            "the maximum is above normal incidence: {normal} -> {peak}"
        );
        assert!(
            grazing < normal,
            "at grazing the metal mirrors: {grazing} vs {normal} at 0 deg"
        );
        assert!(grazing < peak);
        // Monotone on the way up to the maximum, and on the way down from it.
        let at = |deg: f64| fresnel_absorbance(0.27, 3.40, deg.to_radians());
        for deg in [10.0, 20.0, 30.0, 40.0, 50.0, 60.0] {
            assert!(
                at(deg) > at(deg - 10.0),
                "rising until the maximum at {deg} deg"
            );
        }
        for deg in [75.0, 80.0, 85.0, 89.0] {
            assert!(
                at(deg) < at(deg - 5.0),
                "falling toward grazing at {deg} deg"
            );
        }
        // The Brewster angle of a lossless dielectric is where |r_p| = 0: the
        // p-polarised wave goes straight through, the s-polarised one does not,
        // so the unpolarised average couples *less* than at normal incidence
        // (0.926 against 0.960 for glass). The coupled fraction is transmitted,
        // not absorbed — with k = 0 there is no loss to absorb it.
        let brewster = fresnel_absorbance(1.5, 0.0, 1.5f64.atan());
        assert!((brewster - 0.926_036).abs() < 1e-6, "Brewster: {brewster}");
        assert!(brewster < fresnel_absorbance(1.5, 0.0, 0.0));
    }

    #[test]
    fn fresnel_absorbance_refuses_a_non_physical_input() {
        for (n, k, th) in [
            (0.0, 1.0, 0.0),
            (-1.0, 1.0, 0.0),
            (f64::NAN, 1.0, 0.0),
            (1.0, -0.1, 0.0),
            (1.0, f64::NAN, 0.0),
            (1.0, 1.0, -0.1),
            (1.0, 1.0, std::f64::consts::FRAC_PI_2),
            (1.0, 1.0, f64::NAN),
        ] {
            assert!(
                std::panic::catch_unwind(|| fresnel_absorbance(n, k, th)).is_err(),
                "({n}, {k}, {th}) must be refused"
            );
        }
    }

    #[test]
    fn the_optical_helper_is_not_wired_into_the_machine() {
        // The helper takes its constants from the caller: the machine carries no
        // absorptivity field and reads none, so a delivered watt stays a
        // delivered watt (the plant's map is anchored on delivered power).
        let m = machine(MachineError::none());
        let text = format!("{:?}", m.errors());
        assert!(
            !text.contains("absor"),
            "no absorptivity in the machine: {text}"
        );
        assert!(MachineError::none().is_ideal());
    }
}
