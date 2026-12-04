//! The reactive keyhole plant's constants, and the steady-depth map they make.
//!
//! **Model-level only: this is not a weld recipe and it predicts no weld
//! penetration.** Everything below is read from [`crate::Sources`]
//! (`config/sources.json`) and fails closed when an entry is absent.
//!
//! # The steady-state depth map `d_ss(P, v)`
//!
//! ```text
//! d_ss(P, v) = k * P^p * (v / v_anchor)^q      p = 1/4,  q = -1
//! ```
//!
//! * `p` is [`Sources`]'s `plant.depth_exponent_p` (0.25): Semak's quarter-power
//!   keyhole-growth scaling, carried as a labelled assumption because the paper
//!   is outside the embedded corpus snapshot.
//! * `q` is `plant.depth_exponent_v` (-1): the classic energy-per-length
//!   scaling `d ~ P/v`, derived in the ledger from `d = v* * t_i` with
//!   `t_i ~ D_spot / v_feed`.
//! * `k` is fixed by **one anchor**, the only (P, v, d) triple the corpus
//!   carries for the Al-Cu battery tab: Sokolov et al. 2020 weld the
//!   Al 450 µm / Ni-plated Cu 300 µm lap joint at 175 mm/s, and 800 W core-only
//!   gives 0.68 ± 0.03 mm. `800 W` is itself derived in the ledger as
//!   `joint.alcu.core_min_w + laser.power_step_limit_w` = 650 + 150 W.
//!
//! The map is then **clamped to the selected joint's geometry**: a keyhole
//! cannot be deeper than the joint it is drilling, so `d_ss` saturates at
//! `top_um + bottom_um` and the model reports that as *blow-through* (the
//! keyhole has left the joint) rather than as a depth.
//!
//! # Three anchors, not a map
//!
//! The corpus gives **three anchors** for this joint — 650 W penetrates,
//! 800 W gives 0.68 mm, 650 W + 900 W ring gives 0.78 mm — and no `d(P, v)`
//! surface at all. The quarter-power law is the *shape* the ledger assumes to
//! join two of them; it is not a fit, it is not validated away from the Al-Cu
//! tab, and it is not a predicted penetration. Every KPI computed on top of it
//! is a **relative** statement between controllers, never an absolute depth.

use crate::sources::Sources;

/// Ambient temperature of the thermal model, in °C.
///
/// **A model choice, not a ledger entry**: the sources are silent on the
/// ambient temperature of the cell Kaufmann et al. measured, so the model
/// states the 25 °C of a laboratory rather than inventing a source for it.
pub const AMBIENT_C: f64 = 25.0;

/// Every constant the reactive plant reads, resolved once from the ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantConstants {
    /// `keyhole.collapse_time_s` — Kroos' capillary collapse time, the plant's
    /// time constant when the keyhole *shrinks*.
    pub collapse_time_s: f64,
    /// `keyhole.growth_speed_min_m_s` — the lower edge of the keyhole-growth
    /// band, `v*` in `tau_up = d_ss / v*` (the time to grow).
    pub growth_speed_m_s: f64,
    /// `plant.depth_exponent_p` — the quarter-power exponent.
    pub depth_exponent_p: f64,
    /// `plant.depth_exponent_v` — the speed exponent (negative: faster is
    /// shallower).
    pub speed_exponent: f64,
    /// `plant.thermal_tau_s` — the melt-pool thermal time constant the
    /// temperature path lags with.
    pub thermal_tau_s: f64,
    /// `joint.alcu.core_min_w` — the anchor's lower power (650 W).
    pub anchor_power_w: f64,
    /// `joint.alcu.core_min_w + laser.power_step_limit_w` — the anchor's upper
    /// power (800 W), derived exactly as the ledger derives the step limit.
    pub anchor_power_hi_w: f64,
    /// `joint.alcu.speed_mm_s` — the anchor's travel speed (175 mm/s).
    pub anchor_speed_mm_s: f64,
    /// `joint.alcu.pwc_core_only_mm` — the anchor's penetration depth at
    /// `anchor_power_hi_w`, in **µm** (680).
    pub anchor_depth_um: f64,
    /// `cell.tcrit_c` — the cell-temperature limit of the verdict (65 °C).
    pub tcrit_c: f64,
    /// `sensor.oct_spot_um` — the OCT spot the beam-offset scenario moves off
    /// the keyhole (34 µm).
    pub oct_spot_um: f64,
}

impl PlantConstants {
    /// The ledger keys the reactive plant needs. [`PlantConstants::from_sources`]
    /// requires every one of them, so the first absent key is the panic.
    pub const REQUIRED: &'static [&'static str] = &[
        "keyhole.collapse_time_s",
        "keyhole.growth_speed_min_m_s",
        "plant.depth_exponent_p",
        "plant.depth_exponent_v",
        "plant.thermal_tau_s",
        "joint.alcu.core_min_w",
        "joint.alcu.speed_mm_s",
        "joint.alcu.pwc_core_only_mm",
        "laser.power_step_limit_w",
        "cell.tcrit_c",
        "sensor.oct_spot_um",
    ];

    /// Resolve every constant from `sources`, **panicking with the name of the
    /// first absent key**. There is no default, no fallback and no partial
    /// plant: a model that cannot find its constants is not built.
    pub fn from_sources(sources: &Sources) -> Self {
        // Touch every required key up front so the panic names the key even
        // when a later field would have been computable without it.
        for key in Self::REQUIRED {
            let _ = sources.value(key);
        }
        let anchor_power_w = sources.value("joint.alcu.core_min_w");
        let step_limit = sources.value("laser.power_step_limit_w");
        PlantConstants {
            collapse_time_s: sources.value("keyhole.collapse_time_s"),
            growth_speed_m_s: sources.value("keyhole.growth_speed_min_m_s"),
            depth_exponent_p: sources.value("plant.depth_exponent_p"),
            speed_exponent: sources.value("plant.depth_exponent_v"),
            thermal_tau_s: sources.value("plant.thermal_tau_s"),
            anchor_power_w,
            // 800 W = 650 W + 150 W: the ledger's own derivation of the step
            // limit, reused so the map has a single source for the anchor.
            anchor_power_hi_w: anchor_power_w + step_limit,
            anchor_speed_mm_s: sources.value("joint.alcu.speed_mm_s"),
            anchor_depth_um: sources.value("joint.alcu.pwc_core_only_mm") * 1.0e3,
            tcrit_c: sources.value("cell.tcrit_c"),
            oct_spot_um: sources.value("sensor.oct_spot_um"),
        }
    }

    /// The map's constant `k`, in `µm / W^p / (mm/s)^q`, fixed by the Sokolov
    /// anchor: `d_ss(800 W, 175 mm/s) = 680 µm` for the Al 450 / Cu 300 tab.
    pub fn k_um(&self) -> f64 {
        self.anchor_depth_um
            / (self.anchor_power_hi_w.powf(self.depth_exponent_p)
                * (self.anchor_speed_mm_s / self.anchor_speed_mm_s).powf(self.speed_exponent))
    }

    /// The **unclamped** steady-state depth of the map, in µm.
    ///
    /// Monotonically increasing in `power_w` (`p > 0`) and decreasing in
    /// `speed_mm_s` (`q < 0`) — asserted in the tests, and the only reason the
    /// plant answers a power change at all.
    pub fn d_ss_raw_um(&self, power_w: f64, speed_mm_s: f64) -> f64 {
        let p = power_w.max(0.0);
        let v = (speed_mm_s / self.anchor_speed_mm_s).max(f64::MIN_POSITIVE);
        self.k_um() * p.powf(self.depth_exponent_p) * v.powf(self.speed_exponent)
    }

    /// The steady-state depth **clamped to the joint's geometry**, in µm, and
    /// whether the clamp bound.
    ///
    /// A keyhole cannot be deeper than the joint it drills, so the map
    /// saturates at `top_um + bottom_um`. `(depth, true)` therefore means "the
    /// power asked for more depth than this joint has" — the model's
    /// blow-through, which the verdict treats as scrap rather than as a depth.
    pub fn d_ss_um(
        &self,
        power_w: f64,
        speed_mm_s: f64,
        top_um: f64,
        bottom_um: f64,
    ) -> (f64, bool) {
        let raw = self.d_ss_raw_um(power_w, speed_mm_s);
        let max = (top_um + bottom_um).max(0.0);
        if raw > max {
            (max, true)
        } else {
            (raw.max(0.0), false)
        }
    }

    /// Time constant of a keyhole that has to **grow** to `d_ss`: the time the
    /// growth front needs to cover the distance at the ledger's `v*`
    /// (`tau_up = d_ss / v*`). A deeper keyhole takes longer to reach.
    pub fn tau_up_s(&self, d_ss_um: f64) -> f64 {
        (d_ss_um * 1.0e-6 / self.growth_speed_m_s).max(0.0)
    }

    /// Time constant of a keyhole that **collapses**: Kroos' capillary time
    /// `sqrt(r0^3 rho / gamma)`, carried by the ledger as
    /// `keyhole.collapse_time_s` (55 µs).
    pub fn tau_down_s(&self) -> f64 {
        self.collapse_time_s
    }

    /// The time constant the plant uses for a step toward `d_ss` from `depth`:
    /// growth is limited by the growth front, collapse by capillarity.
    pub fn tau_s(&self, depth_um: f64, d_ss_um: f64) -> f64 {
        if d_ss_um > depth_um {
            self.tau_up_s(d_ss_um)
        } else {
            self.tau_down_s()
        }
    }

    /// Steady-state peak temperature at the probe, in °C, for a delivered
    /// power: `T_ambient + (T_crit - T_ambient) * P / P_anchor`.
    ///
    /// **A labelled model choice.** The ledger's only temperature figure is
    /// Kaufmann et al.'s 65 °C measured 20 mm from an EN AW-6082 weld, so the
    /// model anchors the line at the anchor power and labels the slope as an
    /// assumption: it is *not* a thermal model of a cell. The consequence is
    /// deliberate and honest — the nominal power sits exactly at `T_crit`, so
    /// the loop has **no thermal headroom above it**: any power the loop adds
    /// to chase depth is bought with cell temperature.
    pub fn temp_ss_c(&self, delivered_power_w: f64) -> f64 {
        AMBIENT_C + (self.tcrit_c - AMBIENT_C) * (delivered_power_w / self.anchor_power_w)
    }

    /// The DOIs of every entry the plant reads, in ledger order, with the
    /// entries that claim no paper left out.
    pub fn dois(&self, sources: &Sources) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for key in Self::REQUIRED {
            if let Some(doi) = sources.doi(key) {
                if !doi.is_empty() && !out.iter().any(|d| d == doi) {
                    out.push(doi.to_string());
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> PlantConstants {
        PlantConstants::from_sources(Sources::load())
    }

    #[test]
    fn the_map_hits_both_anchors() {
        let p = c();
        // 800 W core only -> 0.68 mm (Sokolov 2020, the anchor the map is
        // fixed by, so this is a round trip, not a validation).
        let d800 = p.d_ss_raw_um(p.anchor_power_hi_w, p.anchor_speed_mm_s);
        assert!((d800 - 680.0).abs() < 1e-9, "d_ss(800 W) = {d800}");
        assert_eq!(p.anchor_power_hi_w, 800.0, "650 W + 150 W");
        // 650 W must land in the 450-680 um band the task quotes for the
        // Al 450 um joint: the quarter-power shape puts it just under 800 W.
        let d650 = p.d_ss_raw_um(p.anchor_power_w, p.anchor_speed_mm_s);
        assert!((450.0..=680.0).contains(&d650), "d_ss(650 W) = {d650}");
        assert!(d650 < d800, "650 W must be shallower than 800 W");
        // The third anchor (650 W core + 900 W ring -> 0.78 mm) is *not* on the
        // map: the ring is a second beam the model does not carry, and feeding
        // its power into the core-only law lands somewhere else. Recorded here
        // so nobody mistakes the two-anchor map for a fit through all three.
        let ring = p.d_ss_raw_um(p.anchor_power_w + 900.0, p.anchor_speed_mm_s);
        assert!(
            (ring - 780.0).abs() > 5.0,
            "the map must not claim the ring anchor: {ring} vs 780 +- 20 um"
        );
    }

    #[test]
    fn the_map_is_monotone_in_power_and_speed() {
        let p = c();
        // Up in power ...
        let mut last = f64::MIN;
        for w in [100.0, 300.0, 650.0, 800.0, 1_200.0] {
            let d = p.d_ss_raw_um(w, 175.0);
            assert!(d > last, "d_ss({w} W) = {d} did not rise above {last}");
            last = d;
        }
        // ... and down in speed.
        let mut last = f64::MAX;
        for v in [50.0, 100.0, 175.0, 300.0, 600.0] {
            let d = p.d_ss_raw_um(650.0, v);
            assert!(d < last, "d_ss({v} mm/s) = {d} did not fall below {last}");
            last = d;
        }
    }

    #[test]
    fn the_joint_geometry_clamps_the_map() {
        let p = c();
        // The Al-Cu tab is 750 um thick: 2 kW asks for far more than that.
        let (d, clamped) = p.d_ss_um(2_000.0, 175.0, 450.0, 300.0);
        assert!(clamped, "2 kW must blow through a 750 um joint");
        assert!((d - 750.0).abs() < 1e-9, "the clamp is the joint's total thickness: {d}");
        // Inside the joint the clamp is silent.
        let (d, clamped) = p.d_ss_um(650.0, 175.0, 450.0, 300.0);
        assert!(!clamped);
        assert!(d > 450.0 && d < 750.0, "{d}");
        // A zero-thickness joint has no depth to offer.
        let (d, clamped) = p.d_ss_um(650.0, 175.0, 0.0, 0.0);
        assert!(clamped && d == 0.0, "{d}");
    }

    #[test]
    fn growth_is_slower_than_collapse() {
        let p = c();
        assert!(p.tau_down_s() > 0.0);
        assert!((p.tau_down_s() - 5.5e-5).abs() < 1e-12, "Kroos: {}", p.tau_down_s());
        // tau_up = d_ss / v*: 450 um at 1.5 m/s is 300 us, i.e. ~5x collapse.
        let up = p.tau_up_s(450.0);
        assert!((up - 3.0e-4).abs() < 1e-9, "tau_up(450 um) = {up}");
        assert!(up > p.tau_down_s());
        // The plant picks the branch from the direction of the step.
        assert_eq!(p.tau_s(400.0, 500.0), p.tau_up_s(500.0));
        assert_eq!(p.tau_s(500.0, 400.0), p.tau_down_s());
    }

    #[test]
    fn the_thermal_line_sits_at_tcrit_at_the_anchor_power() {
        let p = c();
        assert!((p.temp_ss_c(p.anchor_power_w) - p.tcrit_c).abs() < 1e-9);
        assert!(p.temp_ss_c(0.0) >= AMBIENT_C - 1e-9);
        assert!(p.temp_ss_c(p.anchor_power_w * 1.2) > p.tcrit_c);
        assert!(p.temp_ss_c(p.anchor_power_w * 0.8) < p.tcrit_c);
    }

    #[test]
    fn a_missing_ledger_key_panics_out_of_the_plant() {
        // The real ledger, minus one required key at a time: the plant must
        // refuse to be built and name the key it could not find.
        for key in PlantConstants::REQUIRED {
            let doctored = ledger_without(key);
            let sources = Sources::from_json_str(&doctored);
            assert!(
                sources.doi(key).is_none(),
                "{key}: the doctored ledger must not carry the key"
            );
            let err = std::panic::catch_unwind(|| PlantConstants::from_sources(&sources));
            let msg = panic_message(err);
            assert!(msg.contains(key), "missing {key}: {msg}");
        }
        // The untouched ledger still builds, so the test is not vacuous.
        let sources = Sources::from_json_str(crate::sources::EMBEDDED);
        assert_eq!(PlantConstants::from_sources(&sources), c());
    }

    /// `config/sources.json` with one entry removed (JSON-aware, so the test
    /// cannot be defeated by the file's formatting).
    fn ledger_without(key: &str) -> String {
        let mut json: serde_json::Value =
            serde_json::from_str(crate::sources::EMBEDDED).expect("the embedded ledger parses");
        json["entries"]
            .as_object_mut()
            .expect("entries object")
            .remove(key);
        serde_json::to_string(&json).expect("re-serialise")
    }

    fn panic_message<T: std::fmt::Debug>(err: std::thread::Result<T>) -> String {
        let payload = err.expect_err("the call must panic");
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    }
}
