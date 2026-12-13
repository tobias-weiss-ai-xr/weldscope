//! `StationModel`: the reduced-order station — thermal field, melt front,
//! keyhole and its A-scan behind one plant API.
//!
//! ```text
//!            power_w, speed_mm_s              (what the loop asks for)
//!                     |
//!                     v
//!   +---------------------------------------------------+
//!   | 1-D thermal field, backward Euler (implicit)      |
//!   |   rho cp dT/dt = d/dz(k dT/dz) + q(z)             |
//!   |                   - rho cp (v/L_adv) (T - T_amb)  |
//!   +---------------------------------------------------+
//!     q(z)   absorbed power, spread over the depth the
//!            keyhole has already opened
//!     v/L    the lateral refresh of the moving beam: the
//!            term that makes a faster scan a thinner layer
//!
//!        | melting-point isotherm   | boiling-point isotherm
//!        v                          v
//!   melt front (latent heat)    keyhole depth  ->  depth_um()
//!        \____________ melt film = melt_pool - keyhole ____/
//!                                     |
//!                                     v
//!                       optical keyhole  ->  A-scan (scan())
//! ```
//!
//! **Two depths, on purpose.** The melt front is where the field reaches the
//! melting point (the phase change, with its latent-heat sink); the keyhole is
//! where it reaches the boiling point (the vapour cavity the OCT beam looks
//! down). The melt film is the molten layer between them. The OCT observes the
//! keyhole, so [`StationModel::depth_um`] is the **keyhole** depth and
//! [`StationModel::melt_pool_depth_um`] is the melt-pool depth: they are not the
//! same number and the model never reports one as the other.
//!
//! **Model-level only.** This is a reduced-order physical model built from
//! labelled constants — not a validated CFD/FEA simulation, not a weld recipe,
//! not real sensor data, and it predicts no weld penetration. It has no mesh
//! beyond the 1-D grid, no melt-pool convection, no Marangoni flow, no recoil
//! pressure, no plume attenuation and no measured material data. See
//! `docs/plan-multiphysics.md` and `docs/design-fpga-ai.md` §21.

use std::f64::consts::PI;

use serde::Serialize;

use sim::Sources;

use crate::keyhole::KeyholeOptics;
use crate::material::{ConstantLabel, Material};
use crate::thermal::{deposition_w_m3, Layer, ThermalField};

/// Name the station reports itself under, so a pipeline can label its model.
pub const MODEL_NAME: &str = "multiphysics";

/// Effective radius of the column the absorbed laser power is deposited in, in
/// µm — the area the beam's power is spread over before it is distributed in
/// depth.
///
/// **A labelled in-crate model choice: not a ledger entry, not a measurement,
/// and not fitted to anything.** The ledger's spot sizes (`sensor.laser_spot_*`)
/// are the *beam's* diameters, and a 1-D depth column that drains heat sideways
/// at `v / L_adv` cannot reproduce the lateral accumulation of a real moving
/// melt pool, so it needs a deposition column narrower than the 160 µm
/// multimode focus radius to put the modelled keyhole threshold where the
/// published window has it (the corpus welds this joint core-only at 650-800 W,
/// doi:10.2351/7.0000336). 60 µm does that. It is *not* the keyhole radius, it
/// is *not* calibrated against a cross-section, and the depth it produces is
/// **not** a predicted weld penetration — it is the depth this model's energy
/// balance produces with that choice, labelled as such.
pub const EFFECTIVE_DEPOSITION_RADIUS_UM: f64 = 60.0;

/// Everything the station needs besides its materials.
///
/// Every field is either a ledger entry (the two beam sizes, the two keyhole
/// time constants) or a labelled model choice (the grid, the time step, the
/// A-scan geometry). Nothing here is a measured station dimension.
#[derive(Clone, Debug, PartialEq)]
pub struct StationConfig {
    /// The joint, top sheet first: what the field is built over.
    pub layers: Vec<Layer>,
    /// Cells of the depth grid.
    pub cells: usize,
    /// Ambient temperature in °C (`sim::AMBIENT_C`, a labelled choice).
    pub ambient_c: f64,
    /// Seconds one `advance_with_input` call advances: the control step.
    pub step_s: f64,
    /// Upper bound of the implicit sub-step, in seconds. Backward Euler needs
    /// no CFL limit; this only sets how finely the phase change is resolved.
    pub substep_s: f64,
    /// Effective radius of the deposition column, in metres: the area the
    /// absorbed power is spread over before it is distributed in depth.
    pub deposition_radius_m: f64,
    /// The beam's extent along the scan, in metres: the lateral refresh of the
    /// moving source is `v / advection_length_m`.
    pub advection_length_m: f64,
    /// `v*`: how fast a keyhole grows into fresh material (m/s).
    pub growth_speed_m_s: f64,
    /// Capillary collapse time of a keyhole that is closing, in seconds.
    pub collapse_time_s: f64,
    /// The A-scan generator of the modelled optical keyhole.
    pub optics: KeyholeOptics,
}

impl StationConfig {
    /// A lap joint of `top` over `bottom`, with the beam and keyhole constants
    /// read from the ledger.
    ///
    /// **Model choices, labelled here:** 128 depth cells, a 1 ms control step,
    /// a 25 µs implicit sub-step, and an A-scan of 1024 bins at 4 µm per bin
    /// (a 1.8 mm imaged range). None of them is a station dimension and none of
    /// them claims a source; they set the model's resolution, nothing else.
    /// Panics naming the first absent ledger key.
    pub fn lap(
        top: Material,
        top_um: f64,
        bottom: Material,
        bottom_um: f64,
        sources: &Sources,
    ) -> StationConfig {
        let multimode_um = sources.value("sensor.laser_spot_multimode_um");
        StationConfig {
            layers: vec![
                Layer::new(top, top_um * 1.0e-6),
                Layer::new(bottom, bottom_um * 1.0e-6),
            ],
            cells: 128,
            ambient_c: sim::AMBIENT_C,
            step_s: 1.0e-3,
            substep_s: 25.0e-6,
            deposition_radius_m: EFFECTIVE_DEPOSITION_RADIUS_UM * 1.0e-6,
            advection_length_m: multimode_um * 1.0e-6,
            growth_speed_m_s: sources.value("keyhole.growth_speed_min_m_s"),
            collapse_time_s: sources.value("keyhole.collapse_time_s"),
            optics: KeyholeOptics::new(1024, 4.0),
        }
    }

    /// The Al 450 µm / Cu 300 µm battery-tab joint of the ledger's anchor
    /// (`joint.alcu.top_um` / `joint.alcu.bottom_um`), aluminium on top.
    ///
    /// Geometry only — **not a weld recipe**, and not a claim about any weld.
    pub fn alcu_tab(sources: &Sources) -> StationConfig {
        StationConfig::lap(
            Material::aluminium(sources),
            sources.value("joint.alcu.top_um"),
            Material::copper(sources),
            sources.value("joint.alcu.bottom_um"),
            sources,
        )
    }

    /// The Al/Cu pair of the ledger's anchor at an explicit thickness, so a
    /// test or a scenario can ask how a thinner or a thicker stack behaves.
    ///
    /// **Geometry only — not a weld recipe**, and not a claim about any weld.
    pub fn alcu_joint(top_um: f64, bottom_um: f64) -> StationConfig {
        let sources = Sources::load();
        StationConfig::lap(
            Material::aluminium(sources),
            top_um,
            Material::copper(sources),
            bottom_um,
            sources,
        )
    }

    /// Total thickness of the joint in metres: the deepest a keyhole can go
    /// before it has left the joint.
    pub fn depth_m(&self) -> f64 {
        self.layers.iter().map(|l| l.thickness_m).sum()
    }

    /// The joint's thicknesses in µm, top sheet first.
    pub fn joint_um(&self) -> (f64, f64) {
        let top = self
            .layers
            .first()
            .map(|l| l.thickness_m * 1.0e6)
            .unwrap_or(0.0);
        let bottom = self
            .layers
            .get(1)
            .map(|l| l.thickness_m * 1.0e6)
            .unwrap_or(0.0);
        (top, bottom)
    }

    /// Cross-sectional area the absorbed power is spread over, in m².
    pub fn deposition_area_m2(&self) -> f64 {
        PI * self.deposition_radius_m * self.deposition_radius_m
    }

    /// Depth the A-scan can image, in µm.
    pub fn max_depth_um(&self) -> f64 {
        self.optics.max_depth_um()
    }
}

/// A snapshot of the station's state, for a report.
///
/// Serialisable, so a pipeline can put the physical model's own numbers next to
/// the empirical map's — with the model's name attached, never as a measured
/// depth.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StationStatus {
    /// Always [`MODEL_NAME`].
    pub model: &'static str,
    /// Simulated time in seconds.
    pub time_s: f64,
    /// Power the last call asked for, in W.
    pub power_w: f64,
    /// Travel speed the last call asked for, in mm/s.
    pub speed_mm_s: f64,
    /// Optical keyhole depth in µm: the depth the A-scan shows.
    pub keyhole_depth_um: f64,
    /// Melt-pool depth in µm: the melting-point isotherm.
    pub melt_pool_depth_um: f64,
    /// Melt film below the keyhole in µm: melt pool minus keyhole.
    pub melt_film_depth_um: f64,
    /// Peak temperature of the field in °C.
    pub peak_temperature_c: f64,
    /// Whether the keyhole has left the joint.
    pub blow_through: bool,
    /// `(top, bottom)` thickness in µm.
    pub joint_um: (f64, f64),
}

/// The reduced-order welding station.
#[derive(Clone, Debug, PartialEq)]
pub struct StationModel {
    cfg: StationConfig,
    field: ThermalField,
    keyhole_m: f64,
    melt_m: f64,
    peak_c: f64,
    blow_through: bool,
    vapour_w: f64,
    time_s: f64,
    power_w: f64,
    speed_mm_s: f64,
    last_scan: Vec<f32>,
}

impl StationModel {
    /// Build the station of `cfg`, cold: the field at ambient, no keyhole, no
    /// melt pool. Panics on a configuration the model cannot resolve.
    pub fn new(cfg: StationConfig) -> StationModel {
        assert!(
            cfg.step_s.is_finite() && cfg.step_s > 0.0,
            "step_s must be positive"
        );
        assert!(
            cfg.substep_s.is_finite() && cfg.substep_s > 0.0,
            "substep_s must be positive"
        );
        assert!(
            cfg.deposition_radius_m.is_finite() && cfg.deposition_radius_m > 0.0,
            "deposition_radius_m must be positive"
        );
        assert!(
            cfg.advection_length_m.is_finite() && cfg.advection_length_m > 0.0,
            "advection_length_m must be positive"
        );
        assert!(
            cfg.growth_speed_m_s.is_finite() && cfg.growth_speed_m_s > 0.0,
            "growth_speed_m_s must be positive"
        );
        assert!(
            cfg.collapse_time_s.is_finite() && cfg.collapse_time_s > 0.0,
            "collapse_time_s must be positive"
        );
        let field = ThermalField::new(&cfg.layers, cfg.cells, cfg.ambient_c);
        let peak_c = field.max_temperature_c();
        // The A-scan of a cold station: no keyhole yet, so the surface return
        // and the detector floor are all there is. Non-negative by construction.
        let last_scan = cfg.optics.reflectivity(0.0);
        StationModel {
            cfg,
            field,
            keyhole_m: 0.0,
            melt_m: 0.0,
            peak_c,
            blow_through: false,
            vapour_w: 0.0,
            time_s: 0.0,
            power_w: 0.0,
            speed_mm_s: 0.0,
            last_scan,
        }
    }

    /// The Al/Cu battery-tab station, straight from the ledger.
    ///
    /// **Model-level only, and not a weld recipe**: the joint's geometry comes
    /// from the ledger's anchor entry, the material constants are `assumption`
    /// entries, and nothing here predicts a penetration.
    pub fn alcu_tab() -> StationModel {
        StationModel::new(StationConfig::alcu_tab(Sources::load()))
    }

    /// The station's configuration.
    pub fn config(&self) -> &StationConfig {
        &self.cfg
    }

    /// The 1-D thermal field, for a caller that wants the depth-resolved state.
    pub fn field(&self) -> &ThermalField {
        &self.field
    }

    /// The materials of the joint, top sheet first.
    pub fn materials(&self) -> Vec<&Material> {
        self.cfg.layers.iter().map(|l| &l.material).collect()
    }

    /// Every constant the station runs on, with its provenance label — the
    /// material set, so a report can print it once and be done with it.
    pub fn provenance_labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        let mut out = Vec::new();
        for m in self.materials() {
            out.extend(m.labels(sources));
        }
        out
    }

    /// Seconds one call to [`StationModel::advance_with_input`] advances.
    pub fn step_s(&self) -> f64 {
        self.cfg.step_s
    }

    /// Set the control step, e.g. to a pipeline's A-scan cadence.
    pub fn set_step_s(&mut self, step_s: f64) {
        assert!(
            step_s.is_finite() && step_s > 0.0,
            "step_s must be positive"
        );
        self.cfg.step_s = step_s;
    }

    /// Simulated time in seconds.
    pub fn time_s(&self) -> f64 {
        self.time_s
    }

    /// The joint's thicknesses in µm, top sheet first.
    pub fn joint_um(&self) -> (f64, f64) {
        self.cfg.joint_um()
    }

    /// Weld a joint of a different thickness: the field is rebuilt over the new
    /// layer stack and the thermal state is carried across **by absolute depth**
    /// ([`crate::thermal::ThermalField::carry_state_from`]), so a melt pool the
    /// laser has already paid for is not thrown away when the joint steps.
    ///
    /// The two materials stay the ones the station was built with: this changes
    /// the *geometry* of the joint, and nothing else. The keyhole depth is
    /// clamped to the new thickness, and `blow_through` is left to the next
    /// step, which is the only place that can solve for it.
    ///
    /// **Model-level only, and a labelled model choice**: the resampling
    /// conserves no enthalpy (see `carry_state_from`), and a joint that changes
    /// thickness mid-seam is a scenario the corpus does not weld — the model
    /// answers it because a closed loop has to, not because it was measured.
    /// Panics when either thickness is not a finite positive number: a sheet of
    /// zero thickness is not a layer the field can resolve.
    pub fn set_joint_um(&mut self, top_um: f64, bottom_um: f64) {
        for (name, um) in [("top_um", top_um), ("bottom_um", bottom_um)] {
            assert!(
                um.is_finite() && um > 0.0,
                "{name} must be a finite positive thickness in um, got {um}"
            );
        }
        let mut layers = self.cfg.layers.clone();
        assert!(
            layers.len() >= 2,
            "the station needs a two-sheet joint to re-thickness"
        );
        layers[0].thickness_m = top_um * 1.0e-6;
        layers[1].thickness_m = bottom_um * 1.0e-6;
        let mut field = ThermalField::new(&layers, self.cfg.cells, self.cfg.ambient_c);
        field.carry_state_from(&self.field);
        self.field = field;
        self.cfg.layers = layers;
        let depth_m = self.cfg.depth_m();
        self.keyhole_m = self.keyhole_m.min(depth_m);
        self.melt_m = self.melt_m.min(depth_m);
    }

    /// The **optical keyhole** depth in µm: what the A-scan of
    /// [`StationModel::scan`] shows, clamped to the joint's thickness.
    ///
    /// `0` while the field has not reached the boiling point anywhere — a
    /// conduction-mode pool has no cavity for the OCT beam to look down, and the
    /// model says so rather than reporting the melt depth as a keyhole.
    pub fn depth_um(&self) -> f32 {
        let depth_m = self.cfg.depth_m();
        (self.keyhole_m.min(depth_m) * 1.0e6) as f32
    }

    /// The **melt-pool** depth in µm: the melting-point isotherm of the field,
    /// i.e. where the latent heat has been paid for.
    pub fn melt_pool_depth_um(&self) -> f32 {
        (self.melt_m * 1.0e6) as f32
    }

    /// The **melt film** below the keyhole in µm: `melt_pool - keyhole`, the
    /// layer of molten material between the cavity and the solid.
    pub fn melt_film_depth_um(&self) -> f32 {
        ((self.melt_m - self.keyhole_m.min(self.cfg.depth_m())).max(0.0) * 1.0e6) as f32
    }

    /// Peak temperature of the field in °C — the melt-pool temperature the model
    /// actually solved for, never above the boiling point.
    pub fn temperature_c(&self) -> f64 {
        self.peak_c
    }

    /// Temperature at `depth_um` below the surface, in °C.
    pub fn temperature_at_um(&self, depth_um: f64) -> f64 {
        self.field.temperature_at_m(depth_um * 1.0e-6)
    }

    /// The field sampled at `samples` evenly spaced depths from the surface to
    /// the back face, in °C: the depth-resolved temperature API.
    pub fn temperature_profile_c(&self, samples: usize) -> Vec<f32> {
        self.field.profile_c(samples)
    }

    /// Whether the keyhole has left the joint: the boiling-point isotherm
    /// reached the back face, so the depth the model demands is more than the
    /// joint has. The reported depth is clamped to the thickness and this says
    /// the clamp bound — a blow-through is scrap, not a depth.
    pub fn blow_through(&self) -> bool {
        self.blow_through
    }

    /// Power the boiling clamp removed on the last step, in W: the
    /// vaporisation loss the model counts but does not resolve.
    pub fn vapour_loss_w(&self) -> f64 {
        self.vapour_w
    }

    /// The A-scan the last call emitted — before the first one, the A-scan of a
    /// cold station: the surface return and the detector floor, nothing else.
    pub fn scan(&self) -> Vec<f32> {
        self.last_scan.clone()
    }

    /// The noise-free depth-domain reflectivity of the keyhole as it stands.
    pub fn reflectivity(&self) -> Vec<f32> {
        self.cfg.optics.reflectivity(self.depth_um() as f64)
    }

    /// The station's state as a report can print it.
    pub fn status(&self) -> StationStatus {
        StationStatus {
            model: MODEL_NAME,
            time_s: self.time_s,
            power_w: self.power_w,
            speed_mm_s: self.speed_mm_s,
            keyhole_depth_um: f64::from(self.depth_um()),
            melt_pool_depth_um: f64::from(self.melt_pool_depth_um()),
            melt_film_depth_um: f64::from(self.melt_film_depth_um()),
            peak_temperature_c: self.peak_c,
            blow_through: self.blow_through,
            joint_um: self.joint_um(),
        }
    }

    /// Advance the station by one control step with `power_w` and
    /// `speed_mm_s`, and return the A-scan of the keyhole it reached.
    ///
    /// This is the plant a depth loop talks to, and the analogue of
    /// `sim::KeyholeModel::advance_with_input`: same inputs, same return, so a
    /// pipeline can swap the empirical map for this model. The step is marched
    /// in implicit sub-steps of at most [`StationConfig::substep_s`], each one
    /// depositing the absorbed power over the depth the keyhole has already
    /// opened, refreshing the column at `v / L_adv`, solving the field, and
    /// moving the keyhole toward the boiling isotherm it finds.
    ///
    /// `power_w` is the power the laser delivers (after its own lag) and
    /// `speed_mm_s` the seam's travel speed. Panics when either is not finite,
    /// when the power is negative or the speed not positive.
    pub fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        assert!(
            power_w.is_finite() && power_w >= 0.0,
            "the station needs a finite, non-negative power, got {power_w}"
        );
        assert!(
            speed_mm_s.is_finite() && speed_mm_s > 0.0,
            "the station needs a finite, positive speed, got {speed_mm_s}"
        );
        let steps = ((self.cfg.step_s / self.cfg.substep_s).ceil() as usize).max(1);
        let dt = self.cfg.step_s / steps as f64;
        for _ in 0..steps {
            self.substep(dt, power_w, speed_mm_s);
        }
        self.time_s += self.cfg.step_s;
        self.power_w = power_w;
        self.speed_mm_s = speed_mm_s;
        self.last_scan = self.cfg.optics.scan(f64::from(self.depth_um()));
        self.last_scan.clone()
    }

    /// Advance `seconds` of simulated time at a fixed operating point and
    /// return the last A-scan: a way to reach a quasi-steady keyhole.
    pub fn advance_for_s(&mut self, power_w: f64, speed_mm_s: f64, seconds: f64) -> Vec<f32> {
        assert!(
            seconds.is_finite() && seconds >= 0.0,
            "seconds must be >= 0, got {seconds}"
        );
        let steps = (seconds / self.cfg.step_s).round() as usize;
        let mut last = self.last_scan.clone();
        for _ in 0..steps {
            last = self.advance_with_input(power_w, speed_mm_s);
        }
        last
    }

    /// One implicit sub-step of the coupled model.
    fn substep(&mut self, dt_s: f64, power_w: f64, speed_mm_s: f64) {
        let cfg = &self.cfg;
        let n = cfg.cells;
        // The keyhole deepens the deposition as it opens: the absorbed power is
        // spread over max(current depth, deposition radius), which is why the
        // source follows the cavity instead of heating the surface alone.
        let scale_m = self.keyhole_m.max(cfg.deposition_radius_m);
        let source = deposition_w_m3(
            power_w,
            cfg.deposition_area_m2(),
            scale_m,
            self.field.cell_m(),
            n,
            self.field.absorptivities(),
        );
        // The lateral refresh of the moving source: v / L_adv.
        let refresh = (speed_mm_s * 1.0e-3) / cfg.advection_length_m;
        let diag = self.field.step_implicit(dt_s, &source, refresh);
        self.vapour_w = diag.vapour_energy_j_m2 * cfg.deposition_area_m2() / dt_s;
        self.peak_c = self.field.max_temperature_c();
        self.melt_m = self.field.melt_front_m();
        // The keyhole is the boiling isotherm, and it moves at a finite rate:
        // growth is limited by the front's speed into fresh material, collapse
        // by the capillary time. That lag is the plant's memory.
        let target = self.field.keyhole_front_m();
        let tau = if target > self.keyhole_m {
            (target / cfg.growth_speed_m_s).max(cfg.collapse_time_s)
        } else {
            cfg.collapse_time_s
        };
        let a = (dt_s / tau).clamp(0.0, 1.0);
        self.keyhole_m += (target - self.keyhole_m) * a;
        // The joint's thickness clamps the depth; the clamp binding is the
        // blow-through, reported as such rather than as a depth.
        let depth_m = cfg.depth_m();
        self.blow_through = target >= depth_m;
        self.keyhole_m = self.keyhole_m.clamp(0.0, depth_m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_builds_from_the_ledger() {
        let m = StationModel::alcu_tab();
        assert_eq!(m.joint_um(), (450.0, 300.0));
        assert!((m.config().depth_m() - 750e-6).abs() < 1e-12);
        assert_eq!(m.materials().len(), 2);
        assert_eq!(m.materials()[0].name, "Al");
        assert_eq!(m.materials()[1].name, "Cu");
        // Cold start: no keyhole, no melt pool, ambient everywhere.
        assert_eq!(m.depth_um(), 0.0);
        assert_eq!(m.melt_pool_depth_um(), 0.0);
        assert_eq!(m.melt_film_depth_um(), 0.0);
        assert!((m.temperature_c() - sim::AMBIENT_C).abs() < 1e-9);
        assert!(!m.blow_through());
        assert_eq!(m.time_s(), 0.0);
        assert_eq!(m.scan().len(), 1024);
        // Even a cold station emits a valid A-scan: finite, non-negative, and
        // carrying the surface return.
        assert!(crate::keyhole::is_valid_scan(&m.scan(), 1024));
        assert!(m.scan()[0] > 0.0, "no surface return: {}", m.scan()[0]);
        // Every constant the station runs on is labelled.
        let labels = m.provenance_labels(Sources::load());
        assert_eq!(labels.len(), 2 * Material::CONSTANTS);
        assert!(labels
            .iter()
            .all(|l| !l.kind.is_empty() && !l.note.is_empty()));
    }

    #[test]
    fn a_bad_configuration_is_refused() {
        let sources = Sources::load();
        let good = StationConfig::alcu_tab(sources);
        for (field, bad) in [
            ("step_s", {
                let mut c = good.clone();
                c.step_s = 0.0;
                c
            }),
            ("substep_s", {
                let mut c = good.clone();
                c.substep_s = -1.0e-5;
                c
            }),
            ("deposition_radius_m", {
                let mut c = good.clone();
                c.deposition_radius_m = 0.0;
                c
            }),
            ("advection_length_m", {
                let mut c = good.clone();
                c.advection_length_m = f64::NAN;
                c
            }),
            ("growth_speed_m_s", {
                let mut c = good.clone();
                c.growth_speed_m_s = 0.0;
                c
            }),
            ("collapse_time_s", {
                let mut c = good.clone();
                c.collapse_time_s = 0.0;
                c
            }),
        ] {
            let err = std::panic::catch_unwind(move || StationModel::new(bad));
            assert!(err.is_err(), "{field} must be refused");
        }
    }

    #[test]
    fn a_bad_input_is_refused() {
        let mut m = StationModel::alcu_tab();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || m.advance_with_input(-1.0, 175.0)
        ))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || m.advance_with_input(800.0, 0.0)
        ))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || m.advance_with_input(f64::NAN, 175.0)
        ))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || m.advance_with_input(800.0, f64::INFINITY)
        ))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || m.advance_for_s(800.0, 175.0, -1.0)
        ))
        .is_err());
    }

    #[test]
    fn a_thickness_step_keeps_the_melt_pool_and_the_field_stays_finite() {
        let mut m = StationModel::alcu_tab();
        m.advance_for_s(800.0, 175.0, 0.05);
        let before = m.status();
        assert!(
            before.melt_pool_depth_um > 0.0,
            "nothing melted: {before:?}"
        );
        assert!(m.field().is_finite());
        // The step of config/scenarios/thickness-step.json: 450/300 -> 400/225.
        m.set_joint_um(400.0, 225.0);
        assert!((m.joint_um().0 - 400.0).abs() < 1e-9 && m.joint_um().1 == 225.0);
        assert!((m.config().depth_m() - 625e-6).abs() < 1e-12);
        // The field is the new joint's, and it is still hot: a cold rebuild
        // would report the ambient temperature and no melt pool at all.
        assert!(m.field().is_finite());
        assert!(
            m.temperature_c() > sim::AMBIENT_C + 100.0,
            "the melt pool was thrown away: {} degC",
            m.temperature_c()
        );
        assert!(m.melt_pool_depth_um() > 0.0);
        assert!(
            m.melt_pool_depth_um() <= 625.0,
            "the melt pool left the new joint: {}",
            m.melt_pool_depth_um()
        );
        // The depth the A-scan shows is clamped to the thinner joint.
        assert!(f64::from(m.depth_um()) <= 625.0);
        // And the model keeps running on the new joint, finitely.
        m.advance_for_s(800.0, 175.0, 0.01);
        assert!(m.field().is_finite());
        assert!(f64::from(m.depth_um()).is_finite() && m.depth_um() >= 0.0);
        // The materials are the ones the station was built with: only the
        // geometry moved.
        assert_eq!(m.materials()[0].name, "Al");
        assert_eq!(m.materials()[1].name, "Cu");
        // A sheet of zero or negative thickness is not a layer the field can
        // resolve, and a non-finite one is refused outright.
        for bad in [(0.0, 225.0), (400.0, 0.0), (-1.0, 225.0), (f64::NAN, 225.0)] {
            let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut n = StationModel::alcu_tab();
                n.set_joint_um(bad.0, bad.1);
            }));
            assert!(err.is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn the_status_is_serialisable_and_names_the_model() {
        let mut m = StationModel::alcu_tab();
        m.advance_for_s(800.0, 175.0, 0.05);
        let status = m.status();
        assert_eq!(status.model, MODEL_NAME);
        let json = serde_json::to_string(&status).expect("serialises");
        assert!(json.contains("multiphysics"), "{json}");
        assert!(json.contains("melt_film_depth_um"), "{json}");
        assert!((status.time_s - 0.05).abs() < 1e-9);
        assert_eq!(status.joint_um, (450.0, 300.0));
    }
}
