//! Closed-loop control: one depth profile → one laser action.
//!
//! **This is a model, not silicon — and not a weld recipe.** Nothing here
//! drives a laser, closes a real loop or holds a validated process window: the
//! "actuator" is two `f64` numbers computed from a [`DepthProfile`] in plain
//! Rust, with gains that were *chosen* (round, documented, uncalibrated) and
//! not identified from any process. What the module does provide is the last
//! link of the chain the crate has been building, so the project shows
//! monitoring → control instead of monitoring alone:
//!
//! ```text
//! SimConfig -> run_mesh -> depth_profile -> control::step -> ControlAction
//!                                                    │
//!                                    laser power + weld speed (model units)
//! ```
//!
//! ## The rule
//!
//! Depth bins grow with depth, so "the measured peak is deeper than the
//! target" is `peak_bin > target_bin`. Heat input has to fall when the weld
//! penetrates too far and rise when it does not penetrate far enough, and the
//! two actuators both move heat input in the same direction — power up, or
//! slower travel, means more energy per millimetre. [`step`] therefore moves
//! **both** knobs together, by the same signed fraction:
//!
//! | measured peak | `u` | laser power | weld speed | `defect` |
//! |---|---|---|---|---|
//! | deeper than target (`err > 0`) | `+` | below base | above base | `over_penetration` |
//! | shallower than target (`err < 0`) | `−` | above base | below base | `incomplete_penetration` |
//! | on target (`err == 0`) | `0` | base | base | `None` |
//! | **no peak** (dark A-scan, [`DepthProfile::has_peak`] false) | — | base | base | `None` |
//!
//! `u = clamp(err · [`GAIN_PER_BIN`], ±[`MAX_ADJUST`])` with `err` in bins.
//! The clamp is what keeps a wild frame from demanding an impossible action:
//! the loop can ask for at most ±20 % of the operating point per frame, never
//! a negative power and never a negative speed.
//!
//! **A dark A-scan is not a correction.** When nothing stands above the noise
//! floor there is no depth to correct against, so the loop holds the last
//! operating point and reports `defect = None` rather than inventing an error
//! out of an argmax. Deciding whether a run of dark frames is a *fault* (optics
//! blocked, keyhole lost) is the job of `crates/detect`, not of this law.
//!
//! ## What is *not* modelled (kept honest)
//!
//! * **No plant, no thermal lag, no actuator dynamics.** [`closed_loop`] maps
//!   a *given* sequence of A-scans to one action per frame; the frames are the
//!   input, not the consequence of the previous action. A real loop closes
//!   through the melt pool (milliseconds of thermal inertia, a laser that
//!   ramps, a stage that accelerates) and none of that is here, so this module
//!   says nothing about stability, overshoot or settling time.
//! * **No deadline is claimed.** The control decision is arithmetic on the
//!   §11 profile and adds no clock to the §10 mesh count, but whether the
//!   decision + actuation fits inside the weld's response time is exactly the
//!   "control deadline stays open" point of §9 — a real-time claim this
//!   repository cannot make.
//! * **The gains are chosen, not calibrated.** [`GAIN_PER_BIN`],
//!   [`MAX_ADJUST`] and [`DEAD_BAND_BINS`] are round numbers with no source;
//!   no paper in `docs/literature.md` identifies them, and no experiment in
//!   this repo does either. They make the law's *shape* executable and
//!   testable, nothing more.
//! * **The operating point is arbitrary and scale-free.** [`BASE_POWER_W`] and
//!   [`BASE_SPEED_MM_S`] exist because [`closed_loop`]'s signature has no
//!   recipe argument. They are round model numbers — not a datasheet value, not
//!   a weld recipe, not attributed to any source — and because the law is
//!   multiplicative, every action scales with them: the loop's behaviour is
//!   independent of the number (asserted in the tests).
//! * **`defect` is this module's book-keeping label.** `incomplete_penetration`
//!   is the repo's own defect class (`crates/sim::Defect::Incomplete`, anchored
//!   by Sokolov et al. 2020, doi:10.2351/7.0000086); `over_penetration` is the
//!   symmetric label this module uses for "deeper than target", not a class
//!   from the corpus. Neither is a verdict — `crates/detect` owns those.
//!
//! ```
//! use fpgasim::{control, SimConfig};
//!
//! // A deep keyhole: the loop asks for less heat input.
//! let config = SimConfig { n: 256, tiles: 4, ..Default::default() };
//! let deep = fpgasim::simulate_spectrum(&config, &control::depth_stimulus(256, 60, 1));
//! let profile = fpgasim::depth_profile(&deep).unwrap();
//! let action = control::step(&profile, 40, control::BASE_POWER_W, control::BASE_SPEED_MM_S);
//!
//! assert!(action.laser_power_w < control::BASE_POWER_W);
//! assert!(action.speed_mm_s > control::BASE_SPEED_MM_S);
//! assert_eq!(action.defect.as_deref(), Some("over_penetration"));
//!
//! // A dark A-scan holds the operating point.
//! let dark = fpgasim::depth_profile(&vec![num_complex::Complex64::new(0.0, 0.0); 128]).unwrap();
//! let held = control::step(&dark, 40, control::BASE_POWER_W, control::BASE_SPEED_MM_S);
//! assert_eq!((held.laser_power_w, held.speed_mm_s), (control::BASE_POWER_W, control::BASE_SPEED_MM_S));
//! assert_eq!(held.defect, None);
//! ```

use crate::post::{depth_profile, DepthProfile};
use crate::{run_mesh, SimConfig, BASELINE_VARIANT};

// ---------------------------------------------------------------------------
// Contract constants (chosen, not calibrated — see the module header)
// ---------------------------------------------------------------------------

/// Model operating point the loop perturbs when no recipe is supplied: laser
/// power in watts. **An arbitrary round number**, not a datasheet value and
/// not a weld recipe; the law is multiplicative, so the loop's behaviour does
/// not depend on it.
pub const BASE_POWER_W: f64 = 1_000.0;

/// Model operating point the loop perturbs when no recipe is supplied: travel
/// speed in mm/s. **An arbitrary round number**, same status as
/// [`BASE_POWER_W`].
pub const BASE_SPEED_MM_S: f64 = 50.0;

/// Proportional gain: fractional actuator change per bin of depth error. A
/// peak 20 bins too deep asks for 10 % less power and 10 % more speed. Chosen
/// round and uncalibrated — no source identifies it.
pub const GAIN_PER_BIN: f64 = 0.005;

/// Largest fractional change the law may demand of either actuator in one
/// frame (±20 %), which also keeps power and speed strictly positive for any
/// non-negative base.
pub const MAX_ADJUST: f64 = 0.20;

/// Depth errors inside this band (in bins) are treated as "on target" and hold
/// the base action. Zero: the law corrects every bin it can measure.
pub const DEAD_BAND_BINS: isize = 0;

/// `defect` label when the measured peak is deeper than the target. This
/// module's own symmetric label, not a class from the corpus.
pub const DEFECT_DEEP: &str = "over_penetration";

/// `defect` label when the measured peak is shallower than the target — the
/// repo's `incomplete penetration` class (`crates/sim::Defect::Incomplete`),
/// anchored by Sokolov et al. 2020, doi:10.2351/7.0000086.
pub const DEFECT_SHALLOW: &str = "incomplete_penetration";

/// Bin of the weak surface reflection in [`depth_stimulus`]: the keyhole sits
/// *below* it, so a stimulus depth must be greater than this.
pub const SURFACE_BIN: usize = 8;

/// Depth excursion of [`ramp_frames`] on either side of the target, in bins.
/// A stimulus span, not a process window.
pub const RAMP_SPAN_BINS: isize = 24;

/// Target bin of the `--control` demo: the keyhole bin the crate's own
/// stimulus produces ([`crate::sample_spectrum_for`] puts it at 300 for the
/// default 2048-point shape).
pub const DEFAULT_TARGET_BIN: usize = 300;

/// Number of frames of the `--control` demo's depth ramp (odd, so one frame
/// lands exactly on the target).
pub const RAMP_FRAMES: usize = 9;

// ---------------------------------------------------------------------------
// The action
// ---------------------------------------------------------------------------

/// One laser action: the operating point the loop asks for, plus the deviation
/// it corrected for.
///
/// `laser_power_w` and `speed_mm_s` are the *absolute* values the loop wants
/// (base scaled by the correction), in watts and mm/s — model units attached
/// to a model operating point, not a weld recipe. `defect` is `None` when the
/// loop held the base action (on target, or a dark A-scan with no peak to
/// correct against) and the deviation label otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlAction {
    /// Laser power the loop asks for, in watts.
    pub laser_power_w: f64,
    /// Travel speed the loop asks for, in mm/s.
    pub speed_mm_s: f64,
    /// The deviation that was corrected for, or `None` if the base action was
    /// held (on target, or no peak in the A-scan).
    pub defect: Option<String>,
}

impl ControlAction {
    /// The base action for an operating point: the values unchanged, no
    /// deviation. Negative bases are clamped to zero rather than propagated.
    pub fn base(base_power_w: f64, base_speed_mm_s: f64) -> Self {
        Self {
            laser_power_w: base_power_w.max(0.0),
            speed_mm_s: base_speed_mm_s.max(0.0),
            defect: None,
        }
    }

    /// Whether this action is the untouched base action (no deviation
    /// corrected for).
    pub fn is_base(&self, base_power_w: f64, base_speed_mm_s: f64) -> bool {
        self.defect.is_none()
            && self.laser_power_w == base_power_w.max(0.0)
            && self.speed_mm_s == base_speed_mm_s.max(0.0)
    }

    /// The JSON object of this action, with its units spelled out so nothing
    /// downstream can read it as a measurement.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "laser_power_w": self.laser_power_w,
            "speed_mm_s": self.speed_mm_s,
            "defect": self.defect,
            "units": UNITS,
        })
    }
}

/// Units label every JSON action carries.
pub const UNITS: &str = "model operating point (W, mm/s) — not a weld recipe, not silicon";

// ---------------------------------------------------------------------------
// The law
// ---------------------------------------------------------------------------

/// The signed fractional correction for one profile, before the actuators are
/// touched: `+0.1` means "10 % less heat input" (deeper than target), `-0.1`
/// means "10 % more" (shallower), `None` means "hold the base action".
///
/// `None` when the profile carries no peak (a dark A-scan has no depth to
/// correct against) or when the peak sits inside [`DEAD_BAND_BINS`] of the
/// target. The magnitude is clamped to [`MAX_ADJUST`], and an out-of-range
/// `target_bin` is simply a large error: it clamps, it never panics.
pub fn correction(profile: &DepthProfile, target_bin: usize) -> Option<f64> {
    if !profile.has_peak() {
        return None;
    }
    let err = profile.peak_bin as isize - target_bin as isize;
    if err.abs() <= DEAD_BAND_BINS {
        return None;
    }
    Some((err as f64 * GAIN_PER_BIN).clamp(-MAX_ADJUST, MAX_ADJUST))
}

/// One control step: map a measured [`DepthProfile`] to the laser action it
/// calls for.
///
/// The rule is the module header's table: a peak **deeper** than `target_bin`
/// reduces power and raises speed; a peak **shallower** than the target raises
/// power and reduces speed; a peak on target, or no peak at all (dark
/// A-scan), keeps `base_power_w` / `base_speed_mm_s` and reports
/// `defect = None`. Both actuators always move together, by the same fraction
/// ([`correction`]), and never by more than [`MAX_ADJUST`].
pub fn step(
    profile: &DepthProfile,
    target_bin: usize,
    base_power_w: f64,
    base_speed_mm_s: f64,
) -> ControlAction {
    let base = ControlAction::base(base_power_w, base_speed_mm_s);
    let Some(u) = correction(profile, target_bin) else {
        return base;
    };
    ControlAction {
        // Deeper than target (u > 0): less power, more travel speed — less
        // energy per millimetre. Shallower (u < 0): the mirror image.
        laser_power_w: (base.laser_power_w * (1.0 - u)).max(0.0),
        speed_mm_s: (base.speed_mm_s * (1.0 + u)).max(0.0),
        defect: Some(if u > 0.0 { DEFECT_DEEP } else { DEFECT_SHALLOW }.to_string()),
    }
}

/// Run the loop over a sequence of A-scans: one [`ControlAction`] per frame.
///
/// The frames are transformed by one mesh run ([`run_mesh`] under
/// [`BASELINE_VARIANT`]), each frame's spectrum becomes a [`DepthProfile`] via
/// [`depth_profile`], and each profile becomes an action via [`step`] against
/// the model operating point ([`BASE_POWER_W`] / [`BASE_SPEED_MM_S`]).
///
/// **The frames are the input, not the plant's answer.** This closes the loop
/// from depth to action; it does not simulate the weld pool reacting to the
/// action (see "What is *not* modelled" in the module header). A frame whose
/// spectrum is not finite yields no profile and is treated as a dark A-scan
/// (base action, `defect = None`) instead of aborting the run.
///
/// An empty `frames` yields no actions. Panics if [`SimConfig::validate`]
/// rejects `config`, or if a frame does not hold exactly `config.n` samples —
/// the same contract as [`run_mesh`].
pub fn closed_loop(
    config: &SimConfig,
    frames: &[Vec<f64>],
    target_bin: usize,
) -> Vec<ControlAction> {
    if frames.is_empty() {
        return Vec::new();
    }
    config
        .validate()
        .expect("closed_loop needs a valid SimConfig");
    let stats = run_mesh(config, frames, BASELINE_VARIANT);
    (0..frames.len())
        .map(|i| {
            step(
                &depth_profile(stats.spectrum(i)).unwrap_or_else(|_| dark_profile()),
                target_bin,
                BASE_POWER_W,
                BASE_SPEED_MM_S,
            )
        })
        .collect()
}

/// A profile with no bins and no peak: what a frame that cannot be turned into
/// a profile looks like to the law.
fn dark_profile() -> DepthProfile {
    DepthProfile {
        bins: Vec::new(),
        peak_bin: 0,
        peak_amp: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Stimulus (a synthetic A-scan, not a weld model)
// ---------------------------------------------------------------------------

/// A deterministic synthetic A-scan of `n` real samples whose keyhole
/// reflection sits at `depth_bin` (peak `|x| = 1`), with a weaker surface
/// reflection at [`SURFACE_BIN`] and a little LCG noise.
///
/// This is a *stimulus* in the sense of [`crate::sample_spectrum_for`]: a
/// Hann-windowed cosine at the requested bin, so that
/// [`depth_profile`] reports `peak_bin == depth_bin`. It is not a weld model
/// and predicts no spectrum — it exists so tests and `--control` can ask for
/// "a frame this deep" without touching the physics.
///
/// Panics if `n` is not a power of two of at least 32, or if `depth_bin` does
/// not leave room for the surface reflection and the window's main lobe
/// (`SURFACE_BIN + 4 <= depth_bin < n/2 - 2`).
pub fn depth_stimulus(n: usize, depth_bin: usize, seed: u64) -> Vec<f64> {
    assert!(
        n.is_power_of_two() && n >= 32,
        "depth_stimulus needs a power-of-two length >= 32, got {n}"
    );
    assert!(
        depth_bin >= SURFACE_BIN + 4 && depth_bin < n / 2 - 2,
        "depth_stimulus needs a depth bin in [{}, {}), got {depth_bin}",
        SURFACE_BIN + 4,
        n / 2 - 2
    );
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut lcg = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let two_pi = std::f64::consts::TAU;
    let mut out = vec![0.0f64; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f64 / n as f64;
        let hann = 0.5 * (1.0 - (two_pi * t).cos());
        let v = (two_pi * depth_bin as f64 * t).cos()
            + 0.3 * (two_pi * SURFACE_BIN as f64 * t).cos()
            + 0.02 * lcg();
        *slot = v * hann;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for v in &mut out {
        *v /= peak;
    }
    out
}

/// A deterministic sequence of `frames` A-scans whose keyhole depth walks from
/// `target_bin - RAMP_SPAN_BINS` to `target_bin + RAMP_SPAN_BINS` in equal
/// steps, crossing the target in the middle (odd `frames` put a frame exactly
/// on target).
///
/// The ramp is a *stimulus* for [`closed_loop`]: it is not a weld pool
/// answering the previous action, and its span is not a process window. It
/// gives `--control` (and the tests) a depth sequence that exercises both
/// directions of the rule and the on-target hold.
///
/// Panics under the same conditions as [`depth_stimulus`], plus when
/// `frames` is zero or the ramp leaves the stimulus's legal bin range.
pub fn ramp_frames(config: &SimConfig, target_bin: usize, frames: usize) -> Vec<Vec<f64>> {
    assert!(frames > 0, "ramp_frames needs at least one frame");
    let lo = target_bin as isize - RAMP_SPAN_BINS;
    let hi = target_bin as isize + RAMP_SPAN_BINS;
    let first = lo.max((SURFACE_BIN + 4) as isize) as usize;
    let last = hi.min((config.n / 2 - 3) as isize) as usize;
    (0..frames)
        .map(|i| {
            let depth = if frames == 1 {
                target_bin
            } else {
                first + (last - first) * i / (frames - 1)
            };
            depth_stimulus(config.n, depth, DEFAULT_STIMULUS_SEED)
        })
        .collect()
}

/// Seed of [`ramp_frames`]'s noise, fixed so `--control` reproduces.
pub const DEFAULT_STIMULUS_SEED: u64 = 0x5EED_C017;

/// The JSON view of a whole action sequence: every action with its units, plus
/// the counts a reader of `--control` wants. **A model, not silicon**: the
/// `units` and `model` keys say so on every line.
pub fn summary(actions: &[ControlAction]) -> serde_json::Value {
    serde_json::json!({
        "frames": actions.len(),
        "held": actions.iter().filter(|a| a.defect.is_none()).count(),
        "reduced_power": actions
            .iter()
            .filter(|a| a.defect.as_deref() == Some(DEFECT_DEEP))
            .count(),
        "raised_power": actions
            .iter()
            .filter(|a| a.defect.as_deref() == Some(DEFECT_SHALLOW))
            .count(),
        "gain_per_bin": GAIN_PER_BIN,
        "max_adjust": MAX_ADJUST,
        "dead_band_bins": DEAD_BAND_BINS,
        "actions": actions.iter().map(ControlAction::to_json).collect::<Vec<_>>(),
        "units": UNITS,
        "model": "closed-loop control law on simulated depth profiles — not silicon, no plant modelled",
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{simulate_spectrum, SimConfig, DEFAULT_SEED};
    use num_complex::Complex64;

    /// A small, fast mesh for the loop tests.
    fn small() -> SimConfig {
        SimConfig {
            n: 256,
            tiles: 4,
            ..Default::default()
        }
    }

    /// A profile with its dominant peak at `bin` (deep = large bin).
    fn profile_at(bin: usize) -> DepthProfile {
        let mut spectrum = vec![Complex64::new(0.0, 0.0); 128];
        for (i, z) in spectrum.iter_mut().enumerate() {
            *z = Complex64::new(1.0e-3 * (i % 7) as f64, 0.0);
        }
        spectrum[bin] = Complex64::new(5.0, 0.0);
        depth_profile(&spectrum).expect("128 bins")
    }

    fn action_at(bin: usize, target_bin: usize) -> ControlAction {
        step(&profile_at(bin), target_bin, 1000.0, 50.0)
    }

    // ---- the rule ---------------------------------------------------------

    /// Deeper than target: less power *and* more travel speed (less energy per
    /// millimetre), labelled as the deep deviation.
    #[test]
    fn deep_profile_reduces_power_and_raises_speed() {
        let a = action_at(120, 100);
        assert!(
            a.laser_power_w < 1000.0,
            "power {} must fall below the base",
            a.laser_power_w
        );
        assert!(
            a.speed_mm_s > 50.0,
            "speed {} must rise above the base",
            a.speed_mm_s
        );
        assert_eq!(a.defect.as_deref(), Some(DEFECT_DEEP));
        assert!(!a.is_base(1000.0, 50.0));
        // 20 bins deep at 0.5 % per bin: exactly 10 %.
        assert!((a.laser_power_w - 900.0).abs() < 1e-9);
        assert!((a.speed_mm_s - 55.0).abs() < 1e-9);
    }

    /// Shallower than target: more power *and* less travel speed — the mirror
    /// image of the deep case.
    #[test]
    fn shallow_profile_raises_power_and_lowers_speed() {
        let a = action_at(80, 100);
        assert!(a.laser_power_w > 1000.0, "power {}", a.laser_power_w);
        assert!(a.speed_mm_s < 50.0, "speed {}", a.speed_mm_s);
        assert_eq!(a.defect.as_deref(), Some(DEFECT_SHALLOW));
        assert!((a.laser_power_w - 1100.0).abs() < 1e-9);
        assert!((a.speed_mm_s - 45.0).abs() < 1e-9);

        // The two directions are exact mirrors of each other.
        let deep = action_at(120, 100);
        assert!((deep.laser_power_w - 2000.0 + a.laser_power_w).abs() < 1e-9);
        assert!((deep.speed_mm_s - 100.0 + a.speed_mm_s).abs() < 1e-9);
    }

    /// One bin is enough to correct: the law has no hidden dead band.
    #[test]
    fn a_single_bin_of_error_corrects() {
        assert_eq!(DEAD_BAND_BINS, 0);
        let deep = action_at(101, 100);
        let shallow = action_at(99, 100);
        assert!(deep.laser_power_w < 1000.0 && deep.speed_mm_s > 50.0);
        assert!(shallow.laser_power_w > 1000.0 && shallow.speed_mm_s < 50.0);
    }

    /// No peak: hold the base action, report no defect — the loop must not
    /// invent an error out of an argmax.
    #[test]
    fn dark_profile_keeps_the_base_action() {
        for spectrum in [
            vec![Complex64::new(0.0, 0.0); 128], // silent
            vec![Complex64::new(2.0, 0.0); 128], // flat: max == floor
        ] {
            let profile = depth_profile(&spectrum).unwrap();
            assert!(!profile.has_peak());
            let a = step(&profile, 100, 1000.0, 50.0);
            assert_eq!(a.laser_power_w, 1000.0);
            assert_eq!(a.speed_mm_s, 50.0);
            assert_eq!(a.defect, None, "a dark A-scan is not a correction");
            assert!(a.is_base(1000.0, 50.0));
        }
        // An empty profile (no bins at all) is dark too, not a panic.
        let empty = DepthProfile {
            bins: Vec::new(),
            peak_bin: 0,
            peak_amp: 0.0,
        };
        assert_eq!(correction(&empty, 100), None);
    }

    /// On target: hold the base action, report no defect.
    #[test]
    fn on_target_profile_holds_the_base_action() {
        let a = action_at(100, 100);
        assert!(a.is_base(1000.0, 50.0));
        assert_eq!(a.defect, None);
        assert_eq!(correction(&profile_at(100), 100), None);
    }

    /// Both actuators move by the same fraction, in opposite directions, and
    /// never by more than `MAX_ADJUST` — a wild frame cannot demand an
    /// impossible action.
    #[test]
    fn correction_is_bounded_and_symmetric() {
        assert_eq!(MAX_ADJUST, 0.20);
        assert_eq!(GAIN_PER_BIN, 0.005);
        let wild = action_at(127, 80); // 47 bins deep -> clamped at +20 %
        assert!((wild.laser_power_w - 800.0).abs() < 1e-9);
        assert!((wild.speed_mm_s - 60.0).abs() < 1e-9);
        let inverse = action_at(1, 100); // 99 bins shallow -> clamped at -20 %
        assert!((inverse.laser_power_w - 1200.0).abs() < 1e-9);
        assert!((inverse.speed_mm_s - 40.0).abs() < 1e-9);

        for bin in [1, 40, 99, 101, 127] {
            let a = action_at(bin, 100);
            let dp = a.laser_power_w / 1000.0;
            let ds = a.speed_mm_s / 50.0;
            assert!(
                (dp + ds - 2.0).abs() < 1e-12,
                "same fraction, opposite sign"
            );
            assert!((1.0 - dp).abs() <= MAX_ADJUST + 1e-12);
            assert!(a.laser_power_w > 0.0 && a.speed_mm_s > 0.0);
        }
    }

    /// The law is multiplicative, so the loop's behaviour does not depend on
    /// the arbitrary operating point.
    #[test]
    fn the_law_is_scale_free() {
        let p = profile_at(120);
        let a = step(&p, 100, 1000.0, 50.0);
        let b = step(&p, 100, 4000.0, 12.5);
        assert!((b.laser_power_w / a.laser_power_w - 4.0).abs() < 1e-12);
        assert!((b.speed_mm_s / a.speed_mm_s - 0.25).abs() < 1e-12);
        assert_eq!(a.defect, b.defect);
    }

    /// An out-of-range target is a large error, not a panic.
    #[test]
    fn an_out_of_range_target_clamps_instead_of_panicking() {
        let a = step(&profile_at(100), 10_000, 1000.0, 50.0);
        assert_eq!(a.defect.as_deref(), Some(DEFECT_SHALLOW));
        assert!((a.laser_power_w - 1200.0).abs() < 1e-9);
        let b = step(&profile_at(100), 0, 1000.0, 50.0);
        assert_eq!(b.defect.as_deref(), Some(DEFECT_DEEP));
        assert!((b.laser_power_w - 800.0).abs() < 1e-9); // 100 bins * 0.5 %, clamped
    }

    /// Deterministic: the same profile gives the same action, bit for bit, and
    /// so does the same frame sequence.
    #[test]
    fn step_is_deterministic() {
        let p = profile_at(120);
        assert_eq!(
            step(&p, 100, BASE_POWER_W, BASE_SPEED_MM_S),
            step(&p, 100, BASE_POWER_W, BASE_SPEED_MM_S)
        );
        assert_eq!(
            step(&p, 100, BASE_POWER_W, BASE_SPEED_MM_S)
                .laser_power_w
                .to_bits(),
            step(&p, 100, BASE_POWER_W, BASE_SPEED_MM_S)
                .laser_power_w
                .to_bits()
        );
    }

    // ---- the stimulus -----------------------------------------------------

    /// `depth_stimulus` really puts the peak where it claims, at several
    /// depths and lengths.
    #[test]
    fn depth_stimulus_puts_the_peak_at_the_requested_bin() {
        for (n, bin) in [(256, 60), (256, 120), (2048, 300), (2048, 900)] {
            let spectrum = simulate_spectrum(
                &SimConfig {
                    n,
                    tiles: 4,
                    ..Default::default()
                },
                &depth_stimulus(n, bin, 7),
            );
            let profile = depth_profile(&spectrum).unwrap();
            assert_eq!(profile.peak_bin, bin, "n = {n}");
            assert!(profile.has_peak());
        }
    }

    /// `depth_stimulus` is reproducible and refuses shapes it cannot build.
    #[test]
    fn depth_stimulus_is_deterministic_and_validated() {
        assert_eq!(depth_stimulus(256, 60, 1), depth_stimulus(256, 60, 1));
        assert_ne!(depth_stimulus(256, 60, 1), depth_stimulus(256, 61, 1));
        assert_ne!(depth_stimulus(256, 60, 1), depth_stimulus(256, 60, 2));
        let frame = depth_stimulus(256, 60, 1);
        assert_eq!(frame.len(), 256);
        assert!((frame.iter().fold(0.0f64, |m, v| m.max(v.abs())) - 1.0).abs() < 1e-12);
    }

    #[test]
    #[should_panic(expected = "depth bin")]
    fn depth_stimulus_refuses_a_shallow_bin() {
        depth_stimulus(256, 2, 1);
    }

    #[test]
    #[should_panic(expected = "power-of-two")]
    fn depth_stimulus_refuses_a_bad_length() {
        depth_stimulus(100, 60, 1);
    }

    /// The ramp crosses the target, spans both directions and reproduces.
    #[test]
    fn ramp_crosses_the_target_in_both_directions() {
        let config = small();
        let frames = ramp_frames(&config, 100, 9);
        assert_eq!(frames.len(), 9);
        assert!(frames.iter().all(|f| f.len() == config.n));
        let depths: Vec<usize> = frames
            .iter()
            .map(|f| {
                depth_profile(&simulate_spectrum(&config, f))
                    .unwrap()
                    .peak_bin
            })
            .collect();
        assert_eq!(depths.len(), 9);
        assert!(
            depths[0] < 100 && depths[8] > 100,
            "ramp must cross {depths:?}"
        );
        assert!(
            depths.windows(2).all(|w| w[0] <= w[1]),
            "monotone {depths:?}"
        );
        assert!(
            depths.iter().any(|&d| d == 100),
            "an odd frame count puts one frame on target: {depths:?}"
        );
        assert_eq!(frames, ramp_frames(&config, 100, 9));
    }

    // ---- the loop ---------------------------------------------------------

    /// One action per frame, in frame order, each one the step of that frame's
    /// own profile.
    #[test]
    fn closed_loop_returns_one_action_per_frame() {
        let config = small();
        let frames = ramp_frames(&config, 100, 9);
        let actions = closed_loop(&config, &frames, 100);

        assert_eq!(actions.len(), frames.len());
        for (action, frame) in actions.iter().zip(frames.iter()) {
            let profile = depth_profile(&simulate_spectrum(&config, frame)).unwrap();
            assert_eq!(
                *action,
                step(&profile, 100, BASE_POWER_W, BASE_SPEED_MM_S),
                "the batch path and the single-frame path must agree"
            );
        }
    }

    /// The sequence really tracks the ramp: shallower frames raise power,
    /// deeper frames reduce it, and the on-target frame holds.
    #[test]
    fn closed_loop_tracks_the_depth_ramp() {
        let config = small();
        let frames = ramp_frames(&config, 100, 9);
        let actions = closed_loop(&config, &frames, 100);
        assert_eq!(actions.len(), 9);

        // Shallow half: more power, less speed.
        for a in &actions[..4] {
            assert!(a.laser_power_w > BASE_POWER_W, "power {}", a.laser_power_w);
            assert!(a.speed_mm_s < BASE_SPEED_MM_S, "speed {}", a.speed_mm_s);
            assert_eq!(a.defect.as_deref(), Some(DEFECT_SHALLOW));
        }
        // On target: hold.
        assert!(actions[4].is_base(BASE_POWER_W, BASE_SPEED_MM_S));
        assert_eq!(actions[4].defect, None);
        // Deep half: less power, more speed.
        for a in &actions[5..] {
            assert!(a.laser_power_w < BASE_POWER_W, "power {}", a.laser_power_w);
            assert!(a.speed_mm_s > BASE_SPEED_MM_S, "speed {}", a.speed_mm_s);
            assert_eq!(a.defect.as_deref(), Some(DEFECT_DEEP));
        }
        // The correction grows with the depth error, monotonically.
        let powers: Vec<f64> = actions.iter().map(|a| a.laser_power_w).collect();
        assert!(
            powers.windows(2).all(|w| w[0] > w[1]),
            "power must fall as the ramp deepens: {powers:?}"
        );
    }

    /// A dark frame inside a sequence holds the base action and does not
    /// disturb its neighbours.
    #[test]
    fn a_dark_frame_holds_the_base_action_inside_a_sequence() {
        let config = small();
        let mut frames = ramp_frames(&config, 100, 3);
        frames[1] = vec![0.0; config.n]; // a silent A-scan
        let actions = closed_loop(&config, &frames, 100);

        assert_eq!(actions.len(), 3);
        assert!(actions[1].is_base(BASE_POWER_W, BASE_SPEED_MM_S));
        assert_eq!(actions[1].defect, None);
        assert_eq!(actions[0].defect.as_deref(), Some(DEFECT_SHALLOW));
        assert_eq!(actions[2].defect.as_deref(), Some(DEFECT_DEEP));
    }

    /// A frame that cannot become a profile (non-finite samples) degrades to a
    /// dark frame instead of aborting the run.
    #[test]
    fn a_non_finite_frame_is_treated_as_dark() {
        let config = small();
        let mut frames = ramp_frames(&config, 100, 3);
        frames[1][17] = f64::NAN;
        let actions = closed_loop(&config, &frames, 100);

        assert_eq!(actions.len(), 3);
        assert!(actions[1].is_base(BASE_POWER_W, BASE_SPEED_MM_S));
        assert_eq!(actions[1].defect, None);
    }

    /// Empty input, empty output — and no mesh run to panic on.
    #[test]
    fn no_frames_give_no_actions() {
        assert!(closed_loop(&small(), &[], 100).is_empty());
    }

    /// Deterministic end to end: the same frames give the same actions, bit
    /// for bit, and the result does not depend on the mesh's schedule seed
    /// (§10's confluence, seen from the control side).
    #[test]
    fn closed_loop_is_deterministic_and_confluent() {
        let config = small();
        let frames = ramp_frames(&config, 100, 9);
        let a = closed_loop(&config, &frames, 100);
        let b = closed_loop(&config, &frames, 100);
        assert_eq!(a, b);
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.laser_power_w.to_bits(), y.laser_power_w.to_bits());
            assert_eq!(x.speed_mm_s.to_bits(), y.speed_mm_s.to_bits());
        }

        // The same frames under other schedule seeds: identical actions.
        let other = small();
        for variant in 0..other.schedule_variants {
            let stats = run_mesh(&other, &frames, variant);
            let actions: Vec<ControlAction> = (0..frames.len())
                .map(|i| {
                    step(
                        &depth_profile(stats.spectrum(i)).unwrap(),
                        100,
                        BASE_POWER_W,
                        BASE_SPEED_MM_S,
                    )
                })
                .collect();
            assert_eq!(actions, a, "variant {variant} must not change the action");
        }
    }

    /// The loop runs on the published default shape too, and lands on the
    /// keyhole peak the crate's own stimulus produces (bin 300).
    #[test]
    fn closed_loop_runs_on_the_default_shape() {
        let config = SimConfig::default();
        let samples = crate::sample_spectrum(DEFAULT_SEED);
        let actions = closed_loop(&config, std::slice::from_ref(&samples), 300);

        assert_eq!(actions.len(), 1);
        assert!(
            actions[0].is_base(BASE_POWER_W, BASE_SPEED_MM_S),
            "the default stimulus peaks at bin 300: {:?}",
            actions[0]
        );
    }

    /// Invalid configurations are refused, like everywhere else in the crate.
    #[test]
    #[should_panic(expected = "valid SimConfig")]
    fn closed_loop_refuses_an_invalid_config() {
        let config = SimConfig {
            n: 2047,
            ..Default::default()
        };
        let _ = closed_loop(&config, &[vec![0.0; 2047]], 300);
    }

    #[test]
    #[should_panic(expected = "real samples")]
    fn closed_loop_refuses_a_wrong_length_frame() {
        let _ = closed_loop(&small(), &[vec![0.0; 128]], 100);
    }

    // ---- the JSON view ----------------------------------------------------

    /// The JSON carries its units and its verdict, so nothing downstream can
    /// read it as a measurement of a laser.
    #[test]
    fn json_carries_units_and_the_deviation_label() {
        let a = action_at(120, 100);
        let j = a.to_json();
        assert!((j["laser_power_w"].as_f64().unwrap() - 900.0).abs() < 1e-9);
        assert!((j["speed_mm_s"].as_f64().unwrap() - 55.0).abs() < 1e-9);
        assert_eq!(j["defect"], serde_json::json!(DEFECT_DEEP));
        assert_eq!(j["units"], serde_json::json!(UNITS));
        assert!(j["units"].as_str().unwrap().contains("not silicon"));

        let held = action_at(100, 100).to_json();
        assert_eq!(held["defect"], serde_json::json!(null));
    }

    /// The sequence summary counts what `--control` prints.
    #[test]
    fn summary_counts_frames_and_directions() {
        let config = small();
        let actions = closed_loop(&config, &ramp_frames(&config, 100, 9), 100);
        let s = summary(&actions);
        assert_eq!(s["frames"], serde_json::json!(9));
        assert_eq!(s["held"], serde_json::json!(1));
        assert_eq!(s["reduced_power"], serde_json::json!(4));
        assert_eq!(s["raised_power"], serde_json::json!(4));
        assert_eq!(s["actions"].as_array().unwrap().len(), 9);
        assert_eq!(s["gain_per_bin"], serde_json::json!(GAIN_PER_BIN));
        assert_eq!(s["max_adjust"], serde_json::json!(MAX_ADJUST));
        assert!(s["model"].as_str().unwrap().contains("not silicon"));
    }
}
