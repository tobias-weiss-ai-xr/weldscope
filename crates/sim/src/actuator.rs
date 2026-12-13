//! The laser actuator: a first-order lag on power, with the band the control
//! law is allowed to ask for.
//!
//! **A model, not silicon and not a laser.** Nothing here drives hardware: it
//! is three ledger constants turned into the simplest dynamics that make the
//! closed loop honest — the loop can *decide* every window, but the laser
//! *answers* on its own time.
//!
//! ```text
//! action (W) --> [ +/-20 % of base per step ] --> [ base +-20 % band ] --> command
//!                                                                        │
//!                                              tau = 24 ms first-order lag  v
//!                                                            delivered = power + offset (-30 W)
//! ```
//!
//! * **Lag** ([`Actuator::step`]): `dP/dt = (command - P) / tau` with
//!   `tau = laser.step_response_s` (24 ms, Schmoeller et al. 2022 — a labelled
//!   assumption, the DOI is outside the embedded corpus snapshot). This is the
//!   term that makes the closed loop a *control* problem: the plant answers a
//!   power change tens of milliseconds after the FPGA has decided it.
//! * **Offset** ([`Actuator::set_offset_w`]): the delivered power is what the
//!   laser actually gives, `laser.power_offset_w` = -30 W below the command
//!   (Schmoeller et al. 2022). The loop has to trim it out; the open loop
//!   cannot, which is one of the two reasons the closed loop holds the window
//!   better.
//! * **Saturation** ([`Actuator::request`]): two clamps, both from the ledger.
//!   A single step may move the command by at most `±20 % of base` —
//!   `fpgasim::control::MAX_ADJUST`, the band §15's law can ask for — and by at
//!   most `laser.power_step_limit_w` (150 W, the largest single power change
//!   Sokolov's published window supports: 800 W - 650 W). The command is then
//!   confined to `base ± 20 %`, because that is the band the law's action
//!   lives in. When either clamp binds, the actuator reports
//!   [`Actuator::saturated`]: the loop asked for something the laser would not
//!   do, which is a KPI ([`crate::Actuator::saturated`] feeds
//!   `saturation_frac`), never a silently clipped action.
//!
//! Travel speed is **not** actuated: `fpgasim::control::step` moves both knobs
//! together, but a seam is welded at one speed, so the loop takes the power
//! half of the action and holds `speed_mm_s` constant per seam.

use crate::sources::Sources;

/// The fractional band around the base power the law may ask for
/// (`fpgasim::control::MAX_ADJUST`, restated so `sim` does not depend on
/// `fpgasim`): ±20 %.
pub const MAX_ADJUST: f64 = 0.20;

/// One laser, one seam: the commanded power, the power it actually delivers
/// and whether the last request was clipped.
#[derive(Clone, Debug, PartialEq)]
pub struct Actuator {
    base_power_w: f64,
    command_w: f64,
    power_w: f64,
    offset_w: f64,
    tau_s: f64,
    step_limit_w: f64,
    saturated: bool,
}

impl Actuator {
    /// A laser at the operating point `base_power_w`, holding that power, with
    /// its dynamics and clamps read from the ledger.
    ///
    /// Panics, naming the key, when the ledger is missing one; and when
    /// `base_power_w` is not finite or not positive.
    pub fn new(base_power_w: f64, sources: &Sources) -> Self {
        assert!(
            base_power_w.is_finite() && base_power_w > 0.0,
            "the actuator needs a positive base power, got {base_power_w}"
        );
        let tau_s = sources.value("laser.step_response_s");
        assert!(
            tau_s > 0.0,
            "laser.step_response_s must be positive: {tau_s}"
        );
        Actuator {
            base_power_w,
            command_w: base_power_w,
            power_w: base_power_w,
            offset_w: sources.value("laser.power_offset_w"),
            tau_s,
            step_limit_w: sources.value("laser.power_step_limit_w"),
            saturated: false,
        }
    }

    /// The operating point the band is measured from, in W.
    pub fn base_power_w(&self) -> f64 {
        self.base_power_w
    }

    /// Largest single step the actuator will make, in W:
    /// `min(±20 % of base, laser.power_step_limit_w)`.
    pub fn step_limit_w(&self) -> f64 {
        self.step_limit_w.min(MAX_ADJUST * self.base_power_w)
    }

    /// The band the command is confined to: `[base - 20 %, base + 20 %]`.
    pub fn band_w(&self) -> (f64, f64) {
        let band = MAX_ADJUST * self.base_power_w;
        (self.base_power_w - band, self.base_power_w + band)
    }

    /// Ask for `target_w`; returns the command the laser actually accepted.
    ///
    /// The step is clamped to [`Actuator::step_limit_w`] and the command to
    /// [`Actuator::band_w`]; [`Actuator::saturated`] reports whether either
    /// clamp changed the request. A non-finite request panics rather than
    /// propagating a NaN into the plant.
    pub fn request(&mut self, target_w: f64) -> f64 {
        assert!(
            target_w.is_finite(),
            "the actuator got a non-finite power request"
        );
        let step = (target_w - self.command_w).clamp(-self.step_limit_w(), self.step_limit_w());
        let (lo, hi) = self.band_w();
        let accepted = (self.command_w + step).clamp(lo, hi).max(0.0);
        self.saturated = (accepted - target_w).abs() > 1e-9;
        self.command_w = accepted;
        accepted
    }

    /// Advance the laser's lag by `dt_s` and return the power it **delivers**
    /// (the lagged command plus the offset, never negative).
    ///
    /// `dt_s` may be larger than `tau_s`: the fraction `dt / tau` is clamped to
    /// 1, so a coarse step cannot make the laser overshoot its command.
    pub fn step(&mut self, dt_s: f64) -> f64 {
        assert!(
            dt_s.is_finite() && dt_s >= 0.0,
            "dt_s must be finite and non-negative"
        );
        // The exact solution of dP/dt = (command - P) / tau over dt_s, not a
        // forward-Euler step: unconditionally stable, and a step wider than tau
        // lands on the command instead of overshooting it.
        let a = 1.0 - (-dt_s / self.tau_s).exp();
        self.power_w += (self.command_w - self.power_w) * a;
        self.delivered_w()
    }

    /// The power the laser is delivering right now, in W (never negative).
    pub fn delivered_w(&self) -> f64 {
        (self.power_w + self.offset_w).max(0.0)
    }

    /// The command the laser is tracking, in W (inside the band).
    pub fn command_w(&self) -> f64 {
        self.command_w
    }

    /// The lagged power before the delivery offset, in W.
    pub fn power_w(&self) -> f64 {
        self.power_w
    }

    /// The delivery offset in W (`laser.power_offset_w`, plus any drift a
    /// scenario applies on top of it).
    pub fn offset_w(&self) -> f64 {
        self.offset_w
    }

    /// Add a scenario's power drift to the delivery offset, in W.
    pub fn set_offset_w(&mut self, offset_w: f64) {
        assert!(offset_w.is_finite(), "the actuator got a non-finite offset");
        self.offset_w = offset_w;
    }

    /// The laser's first-order time constant, in s.
    pub fn tau_s(&self) -> f64 {
        self.tau_s
    }

    /// Whether the last [`Actuator::request`] was clipped by a clamp.
    pub fn saturated(&self) -> bool {
        self.saturated
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn laser(base: f64) -> Actuator {
        Actuator::new(base, Sources::load())
    }

    #[test]
    fn the_constants_come_from_the_ledger() {
        let a = laser(650.0);
        assert!((a.tau_s() - 0.024).abs() < 1e-12, "laser.step_response_s");
        assert!(
            (a.offset_w() - (-30.0)).abs() < 1e-12,
            "laser.power_offset_w"
        );
        assert_eq!(a.band_w(), (520.0, 780.0), "base +- 20 %");
        // min(20 % of 650 = 130 W, Sokolov's 150 W) = 130 W.
        assert!((a.step_limit_w() - 130.0).abs() < 1e-9);
        // A big base makes Sokolov's 150 W the binding step limit.
        let big = laser(1_000.0);
        assert!((big.step_limit_w() - 150.0).abs() < 1e-9);
        assert_eq!(big.band_w(), (800.0, 1_200.0));
    }

    #[test]
    fn saturation_clamps_at_plus_minus_20_percent_of_base() {
        let mut a = laser(650.0);
        // A wild request is clipped to the band, and the actuator says so.
        assert_eq!(a.request(5_000.0), 780.0);
        assert!(a.saturated(), "+20 % of base must report saturated");
        // From 780 W the law may only step 130 W down at a time ...
        assert_eq!(a.request(0.0), 650.0, "one step may move at most 130 W");
        assert!(a.saturated(), "-20 % of base must report saturated");
        // ... so the bottom of the band takes a second step.
        assert_eq!(a.request(0.0), 520.0);
        assert!(a.saturated(), "the band's floor must report saturated");
        // A request inside the band is honoured untouched and not flagged.
        let mut b = laser(650.0);
        assert_eq!(b.request(700.0), 700.0);
        assert!(!b.saturated(), "700 W is inside [520, 780]");
        // A step bigger than 20 % of base is cut even inside the band: from
        // 520 W the law may not jump straight to 780 W (260 W > 130 W).
        let mut c = laser(650.0);
        assert_eq!(c.request(0.0), 520.0, "one step may move at most 130 W");
        assert!(c.saturated());
        assert_eq!(c.request(0.0), 520.0, "and the band's floor holds it there");
        // A non-finite request is refused rather than propagated.
        let mut d = laser(650.0);
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.request(f64::NAN)));
        assert!(err.is_err(), "a non-finite power request must be refused");
    }

    #[test]
    fn the_lag_is_a_first_order_step_response() {
        let mut a = laser(650.0);
        a.request(780.0);
        // One time constant gets 63.2 % of the way, ten get all of it.
        let p1 = a.step(0.024);
        assert!(
            (p1 - (650.0 + 130.0 * (1.0 - (-1f64).exp()) - 30.0)).abs() < 1e-9,
            "after one tau the laser must be at 63.2 % of the step: {p1}"
        );
        for _ in 0..200 {
            a.step(0.024);
        }
        assert!(
            (a.delivered_w() - 750.0).abs() < 1e-6,
            "settles at command + offset"
        );
        assert!((a.power_w() - 780.0).abs() < 1e-6);
        // A step wider than tau cannot overshoot the command.
        let mut b = laser(650.0);
        b.request(520.0);
        assert_eq!(b.step(1.0), 490.0, "dt >> tau clamps at the command");
        // And the delivered power never goes negative, whatever the offset.
        let mut c = laser(10.0);
        c.set_offset_w(-1_000.0);
        assert_eq!(c.delivered_w(), 0.0);
        assert_eq!(c.step(1.0), 0.0);
    }

    #[test]
    fn the_speed_is_not_actuated() {
        // The seam's speed is a scenario constant: nothing in the actuator
        // carries it, which is the model's way of saying "v is not a knob here".
        let a = laser(650.0);
        let text = format!("{a:?}");
        assert!(
            !text.contains("speed"),
            "the actuator must not hold a speed: {text}"
        );
    }
}
