//! `StationModel2D`: the axisymmetric station — the 2-D field, its melt pool,
//! its keyhole and its A-scan behind one plant API.
//!
//! ```text
//!            power_w, speed_mm_s              (what the loop asks for)
//!                     |
//!                     v
//!   +-----------------------------------------------------+
//!   | 2-D axisymmetric field (z x r), ADI (implicit)      |
//!   |   rho cp dT/dt = (1/r) d/dr(k_r r dT/dr) + d/dz(k dT/dz) |
//!   |                   + q(r,z) - rho cp (v/L_adv)(T - T_amb) |
//!   |   k(T), cp(T) from the ledger, Marangoni radial spread |
//!   +-----------------------------------------------------+
//!     q(r,z)  absorbed power: Gaussian in radius, over the depth
//!             the keyhole has opened, after the plume's taper
//!     v/L     the lateral refresh of the moving beam: the term
//!             that makes a faster scan a thinner layer
//!
//!        | melting isotherm      | boiling isotherm
//!        v                       v
//!   melt-pool depth,         keyhole depth  ->  depth_um()
//!   melt-pool width          keyhole radius ->  keyhole_radius_um()
//!                               |
//!                               v
//!              recoil pressure (keyhole-growth drive)  ->  recoil_pressure_pa()
//!              keyhole instability (spatter, pore)      ->  spatter_rate()
//!                               |
//!                               v
//!                 optical keyhole  ->  A-scan (scan())
//! ```
//!
//! **Four separate quantities, on purpose.** The melt-pool depth (the melting
//! isotherm on the axis), the keyhole depth (the boiling isotherm on the axis),
//! the melt-pool *width* (twice the widest melting isotherm) and the keyhole
//! *radius* (the widest boiling isotherm) are four different numbers, and the
//! model never reports one as another. The OCT observes the keyhole, so
//! [`StationModel2D::depth_um`] is the **keyhole** depth, exactly as in the 1-D
//! [`crate::station::StationModel`].
//!
//! **Three phenomenological terms, each one labelled coefficient from the
//! ledger and nothing more:**
//!
//! * **Recoil pressure** — `p = recoil.pressure_ratio * p_atm * (r_kh / w)²`,
//!   the ledger's fraction of the saturated-vapour-pressure scale at the
//!   boiling isotherm (one atmosphere, by the definition of a boiling point),
//!   applied over the fraction of the beam's footprint that is actually at the
//!   boiling point. It is zero for a conduction-mode pool and it is the model's
//!   keyhole-*growth* drive: the deeper the cavity the model asks for, the
//!   faster the keyhole relaxes toward it.
//! * **Plume attenuation** — `exp(-plume.absorption_coeff_m_inv * L_plume)` on
//!   the delivered power, with `L_plume` the keyhole depth the beam has
//!   traversed. It is a path-length taper and **not** a second absorptivity:
//!   `laser.absorptivity_*` already folds plume losses in, and the design note
//!   forbids counting them twice.
//! * **Marangoni / radial melt spread** — the labelled radial transport term of
//!   [`crate::field2d`]: it widens the pool and never drives the depth.
//!
//! **Model-level only.** This is a reduced-order physical model built from
//! labelled constants — not a validated CFD/FEA simulation, not a weld recipe,
//! not real sensor data, and it predicts no weld penetration. Its mesh is not
//! converged (and no mesh study is claimed), its `k(T)` is a clamped linear
//! slope rather than a property table, its recoil is a ratio rather than a
//! vapour-pressure law, and its Marangoni term is an inertial stress balance
//! because the ledger carries no viscosity. Adding a dimension added labelled
//! assumptions, not evidence. See `docs/plan-multiphysics2d.md` and
//! `docs/design-fpga-ai.md` §23.

use std::f64::consts::PI;

use serde::Serialize;

use sim::Sources;

use crate::field2d::{
    deposition_w_m3_2d, ledger_label, Field2D, LinearTempCoeffs, ATMOSPHERIC_PRESSURE_PA,
    COEFFICIENT_REFERENCE_C,
};
use crate::keyhole::KeyholeOptics;
use crate::material::{ConstantLabel, Material};
use crate::thermal::Layer;

/// Name the station reports itself under: the 2-D model, never the 1-D one.
pub const MODEL_NAME_2D: &str = "multiphysics2d";

/// Radius of the modelled disc in µm: how far out in radius the field goes.
///
/// **A labelled in-crate model choice: not a ledger entry, not a station
/// dimension, and not fitted to anything.** The disc has to hold the melt pool
/// with margin, because a pool that reaches its own rim is a mesh artefact —
/// and [`StationModel2D::pool_at_rim`] says so when it happens. With the
/// ledger's 32 radial cells this is 18.75 µm per cell beside the 11.7 µm depth
/// cell, and the widest pool the model produces at 1600 W stays inside it. No
/// mesh study backs the number and none is claimed.
pub const MODELLED_RADIUS_UM: f64 = 600.0;

/// Effective radius of the Gaussian the absorbed laser power is deposited in,
/// in µm.
///
/// **A labelled in-crate model choice: not the beam radius, not a measured
/// spot, and not calibrated against a cross-section.** The ledger's spot sizes
/// are the beam's *diameters* (55 µm single-mode, 320 µm multimode) and neither
/// is the effective radius a 2-D field with the ledger's `assumption`
/// absorptivity couples through. 40 µm puts the modelled keyhole onset inside
/// the published 650-800 W core-power window (Sokolov et al. 2020,
/// doi:10.2351/7.0000336), which is the same reasoning the 1-D column's
/// `EFFECTIVE_DEPOSITION_RADIUS_UM` states and the only thing the number is
/// for. The depth it produces is **not** a predicted weld penetration.
pub const EFFECTIVE_DEPOSITION_RADIUS_UM_2D: f64 = 40.0;

/// Linear growth of the effective deposition radius with cavity depth, in
/// metres per metre.
///
/// **A labelled in-crate model choice.** A focused beam widens with depth; the
/// model carries that as a linear slope because it resolves no Gaussian beam
/// propagation and the ledger carries no beam divergence. `0.05` means the
/// effective source radius grows by 5 % of the keyhole depth — a small
/// schematic widening, not a measured beam divergence, not a calibration.
pub const BEAM_DIVERGENCE_M_PER_M_2D: f64 = 0.05;

/// Default incidence angle of the beam on the local surface normal, in radians.
///
/// **A labelled in-crate model choice: not a measured path angle and not a
/// Fresnel law.** Aryan et al. 2026 resolves temperature- and angle-dependent
/// absorption along non-linear copper paths in a VOF + ray-tracing solver; this
/// model does not implement that solver. It carries only a scalar incidence
/// projection: delivered power scales by `cos(theta)` and is clamped at zero.
/// `0` is normal incidence, which is the axisymmetric default, so the default
/// model's numbers are unchanged. Setting a non-zero angle makes the station
/// shallower; the projection is geometric, not a measured absorptivity.
pub const BEAM_INCIDENCE_RAD_2D: f64 = 0.0;

/// Depth-to-radius aspect ratio at which the model starts calling a keyhole
/// unstable.
///
/// **An in-crate model choice.** No paper in the corpus states an aspect-ratio
/// threshold for this joint; a deep, narrow cavity is the textbook spatter and
/// pore geometry, and 4 is the round number the model draws the line at. A
/// threshold, not a measurement.
pub const KEYHOLE_ASPECT_STABLE: f64 = 4.0;

/// Everything the station needs besides its materials.
///
/// Every field is either a ledger entry (the beam size, the keyhole time
/// constants, the four 2-D coefficients, the grid) or a labelled model choice
/// (the disc's radius, the deposition radius, the A-scan geometry, the implicit
/// sub-step). Nothing here is a measured station dimension.
#[derive(Clone, Debug, PartialEq)]
pub struct Station2DConfig {
    /// The joint, top sheet first: what the field is built over.
    pub layers: Vec<Layer>,
    /// The temperature coefficients of each layer (`k(T)`, `cp(T)`).
    pub temp_coeffs: Vec<LinearTempCoeffs>,
    /// Depth cells of the field (`field2d.cells`).
    pub cells_z: usize,
    /// Radial cells of the field (`field2d.radius_cells`).
    pub cells_r: usize,
    /// Radius of the modelled disc in metres.
    pub radius_m: f64,
    /// Ambient temperature in °C (`sim::AMBIENT_C`, a labelled choice).
    pub ambient_c: f64,
    /// Seconds one `advance_with_input` call advances: the control step
    /// (`field2d.step_s`).
    pub step_s: f64,
    /// Upper bound of the implicit sub-step, in seconds. Alternating direction
    /// implicit needs no CFL limit; this only sets how finely the phase change
    /// and the moving front are resolved.
    pub substep_s: f64,
    /// Effective radius of the Gaussian deposition, in metres.
    pub deposition_radius_m: f64,
    /// Growth of that effective radius with cavity depth, in metres per metre.
    pub beam_divergence_m_per_m: f64,
    /// Temperature coefficient of the effective absorptivity, in 1/K:
    /// `A(T) = A0 * (1 + coeff * (T - 20 degC))`.
    pub absorptivity_temp_coeff_1_k: f64,
    /// Beam incidence angle on the local surface normal, in radians. Delivered
    /// power scales by `cos(theta)`, clamped at zero. A labelled geometric
    /// projection, not a Fresnel law and not a measured path angle.
    pub beam_incidence_rad: f64,
    /// The beam's extent along the scan, in metres: the lateral refresh of the
    /// moving source is `v / advection_length_m`.
    pub advection_length_m: f64,
    /// `v*`: how fast a keyhole grows into fresh material (m/s).
    pub growth_speed_m_s: f64,
    /// Capillary collapse time of a keyhole that is closing, in seconds.
    pub collapse_time_s: f64,
    /// `recoil.pressure_ratio`: the fraction of the recoil-pressure scale the
    /// model applies as a keyhole-growth drive.
    pub recoil_ratio: f64,
    /// `marangoni.gradient`: `|dgamma/dT|` in N/(m K) driving the radial melt
    /// spread.
    pub marangoni_gradient_n_mk: f64,
    /// `plume.absorption_coeff_m_inv`: Beer-Lambert attenuation of the beam by
    /// the vapour plume, in 1/m.
    pub plume_coeff_1_m: f64,
    /// The A-scan generator of the modelled optical keyhole.
    pub optics: KeyholeOptics,
}

impl Station2DConfig {
    /// A lap joint of `top` over `bottom`, every 2-D constant read from the
    /// ledger.
    ///
    /// **Model choices, labelled here:** a 600 µm modelled disc, a 40 µm
    /// effective deposition radius and a 25 µs implicit sub-step, next to the
    /// ledger's 64 x 32 grid, its 1 ms step, its four 2-D coefficients and an
    /// A-scan of 1024 bins at 4 µm per bin. None of the model choices is a
    /// station dimension and none of them claims a source. Panics naming the
    /// first absent ledger key.
    pub fn lap(
        top: Material,
        top_um: f64,
        bottom: Material,
        bottom_um: f64,
        sources: &Sources,
    ) -> Station2DConfig {
        let top_coeffs = LinearTempCoeffs::for_material(&top, sources);
        let bottom_coeffs = LinearTempCoeffs::for_material(&bottom, sources);
        Station2DConfig {
            layers: vec![
                Layer::new(top, top_um * 1.0e-6),
                Layer::new(bottom, bottom_um * 1.0e-6),
            ],
            temp_coeffs: vec![top_coeffs, bottom_coeffs],
            cells_z: sources.value("field2d.cells") as usize,
            cells_r: sources.value("field2d.radius_cells") as usize,
            radius_m: MODELLED_RADIUS_UM * 1.0e-6,
            ambient_c: sim::AMBIENT_C,
            step_s: sources.value("field2d.step_s"),
            substep_s: 25.0e-6,
            deposition_radius_m: EFFECTIVE_DEPOSITION_RADIUS_UM_2D * 1.0e-6,
            beam_divergence_m_per_m: BEAM_DIVERGENCE_M_PER_M_2D,
            absorptivity_temp_coeff_1_k: sources.value("laser.absorptivity_temp_coeff_1_k"),
            beam_incidence_rad: BEAM_INCIDENCE_RAD_2D,
            advection_length_m: sources.value("sensor.laser_spot_multimode_um") * 1.0e-6,
            growth_speed_m_s: sources.value("keyhole.growth_speed_min_m_s"),
            collapse_time_s: sources.value("keyhole.collapse_time_s"),
            recoil_ratio: sources.value("recoil.pressure_ratio"),
            marangoni_gradient_n_mk: sources.value("marangoni.gradient"),
            plume_coeff_1_m: sources.value("plume.absorption_coeff_m_inv"),
            optics: KeyholeOptics::new(1024, 4.0),
        }
    }

    /// The Al 450 µm / Cu 300 µm battery-tab joint of the ledger's anchor
    /// (`joint.alcu.top_um` / `joint.alcu.bottom_um`), aluminium on top.
    ///
    /// Geometry only — **not a weld recipe**, and not a claim about any weld.
    pub fn alcu_tab(sources: &Sources) -> Station2DConfig {
        Station2DConfig::lap(
            Material::aluminium(sources),
            sources.value("joint.alcu.top_um"),
            Material::copper(sources),
            sources.value("joint.alcu.bottom_um"),
            sources,
        )
    }

    /// The Al/Cu pair of the ledger's anchor at an explicit thickness, so a test
    /// or a scenario can ask how a thinner or a thicker stack behaves.
    ///
    /// **Geometry only — not a weld recipe**, and not a claim about any weld.
    pub fn alcu_joint(top_um: f64, bottom_um: f64) -> Station2DConfig {
        let sources = Sources::load();
        Station2DConfig::lap(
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

    /// Cross-sectional area the absorbed laser power is spread over, in m².
    pub fn deposition_area_m2(&self) -> f64 {
        PI * self.deposition_radius_m * self.deposition_radius_m
    }

    /// Fraction of delivered power that reaches the surface under the model's
    /// scalar incidence projection: `cos(theta)`, clamped at zero.
    pub fn incidence_factor(&self) -> f64 {
        self.beam_incidence_rad.cos().max(0.0)
    }

    /// Depth the A-scan can image, in µm.
    pub fn max_depth_um(&self) -> f64 {
        self.optics.max_depth_um()
    }
}

/// A snapshot of the 2-D station's state, for a report.
///
/// Serialisable, so a pipeline can put the 2-D model's own numbers next to the
/// empirical map's — with the model's name attached, never as a measured depth.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StationStatus2D {
    /// Always [`MODEL_NAME_2D`].
    pub model: &'static str,
    /// Simulated time in seconds.
    pub time_s: f64,
    /// Power the last call asked for, in W.
    pub power_w: f64,
    /// Travel speed the last call asked for, in mm/s.
    pub speed_mm_s: f64,
    /// Optical keyhole depth in µm: the depth the A-scan shows.
    pub keyhole_depth_um: f64,
    /// Melt-pool depth in µm: the melting-point isotherm on the axis.
    pub melt_pool_depth_um: f64,
    /// Melt film below the keyhole in µm: melt pool minus keyhole.
    pub melt_film_depth_um: f64,
    /// Melt-pool width in µm: twice the widest melting-point isotherm.
    pub melt_pool_width_um: f64,
    /// Keyhole radius in µm: the widest boiling-point isotherm.
    pub keyhole_radius_um: f64,
    /// Peak temperature of the field in °C.
    pub peak_temperature_c: f64,
    /// Recoil pressure the model applies, in Pa.
    pub recoil_pressure_pa: f64,
    /// Dimensionless spatter-intensity proxy in 0..1.
    pub spatter_rate: f64,
    /// Whether the modelled keyhole is collapsing while deep and narrow.
    pub pore_risk: bool,
    /// Whether the keyhole has left the joint.
    pub blow_through: bool,
    /// Whether the melt pool has reached the modelled rim.
    pub pool_at_rim: bool,
    /// `(top, bottom)` thickness in µm.
    pub joint_um: (f64, f64),
}

/// The reduced-order **axisymmetric** welding station.
#[derive(Clone, Debug, PartialEq)]
pub struct StationModel2D {
    cfg: Station2DConfig,
    field: Field2D,
    /// Keyhole depth in metres: the boiling isotherm the model relaxes toward.
    keyhole_m: f64,
    /// The boiling isotherm the field actually reached, in metres.
    isotherm_m: f64,
    melt_m: f64,
    pool_r_m: f64,
    keyhole_r_m: f64,
    peak_c: f64,
    blow_through: bool,
    pool_at_rim: bool,
    collapsing: bool,
    vapour_w: f64,
    recoil_pa: f64,
    spatter: f64,
    time_s: f64,
    power_w: f64,
    speed_mm_s: f64,
    last_scan: Vec<f32>,
}

impl StationModel2D {
    /// Build the station of `cfg`, cold: the field at ambient, no keyhole, no
    /// melt pool. Panics on a configuration the model cannot resolve.
    pub fn new(cfg: Station2DConfig) -> StationModel2D {
        assert!(
            cfg.step_s.is_finite() && cfg.step_s > 0.0,
            "step_s must be positive"
        );
        assert!(
            cfg.substep_s.is_finite() && cfg.substep_s > 0.0,
            "substep_s must be positive"
        );
        assert!(
            cfg.radius_m.is_finite() && cfg.radius_m > 0.0,
            "radius_m must be positive"
        );
        assert!(
            cfg.deposition_radius_m.is_finite() && cfg.deposition_radius_m > 0.0,
            "deposition_radius_m must be positive"
        );
        assert!(
            cfg.beam_incidence_rad.is_finite()
                && cfg.beam_incidence_rad >= 0.0
                && cfg.beam_incidence_rad <= PI / 2.0,
            "beam_incidence_rad must be in 0..=PI/2"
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
        assert!(
            cfg.recoil_ratio.is_finite() && cfg.recoil_ratio >= 0.0,
            "recoil_ratio must be non-negative"
        );
        assert!(
            cfg.marangoni_gradient_n_mk.is_finite() && cfg.marangoni_gradient_n_mk >= 0.0,
            "marangoni_gradient_n_mk must be non-negative"
        );
        assert!(
            cfg.plume_coeff_1_m.is_finite() && cfg.plume_coeff_1_m >= 0.0,
            "plume_coeff_1_m must be non-negative"
        );
        assert_eq!(
            cfg.temp_coeffs.len(),
            cfg.layers.len(),
            "one set of temperature coefficients per layer"
        );
        let field = Field2D::new(
            &cfg.layers,
            &cfg.temp_coeffs,
            cfg.cells_z,
            cfg.cells_r,
            cfg.radius_m,
            cfg.ambient_c,
        );
        let peak_c = field.max_temperature_c();
        // The A-scan of a cold station: no keyhole yet, so the surface return
        // and the detector floor are all there is. Non-negative by construction.
        let last_scan = cfg.optics.reflectivity(0.0);
        StationModel2D {
            cfg,
            field,
            keyhole_m: 0.0,
            isotherm_m: 0.0,
            melt_m: 0.0,
            pool_r_m: 0.0,
            keyhole_r_m: 0.0,
            peak_c,
            blow_through: false,
            pool_at_rim: false,
            collapsing: false,
            vapour_w: 0.0,
            recoil_pa: 0.0,
            spatter: 0.0,
            time_s: 0.0,
            power_w: 0.0,
            speed_mm_s: 0.0,
            last_scan,
        }
    }

    /// The Al/Cu battery-tab station, straight from the ledger.
    ///
    /// **Model-level only, and not a weld recipe**: the joint's geometry comes
    /// from the ledger's anchor entry, the material constants and all four 2-D
    /// coefficients are `assumption` entries, and nothing here predicts a
    /// penetration.
    pub fn alcu_tab() -> StationModel2D {
        StationModel2D::new(Station2DConfig::alcu_tab(Sources::load()))
    }

    /// The station's configuration.
    pub fn config(&self) -> &Station2DConfig {
        &self.cfg
    }

    /// The 2-D axisymmetric field, for a caller that wants the resolved state.
    pub fn field(&self) -> &Field2D {
        &self.field
    }

    /// The materials of the joint, top sheet first.
    pub fn materials(&self) -> Vec<&Material> {
        self.cfg.layers.iter().map(|l| &l.material).collect()
    }

    /// Every constant the station runs on, with its provenance label — the
    /// material set, the four 2-D coefficients, the grid and the beam
    /// constants — so a report can print it once and be done with provenance.
    pub fn provenance_labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        let mut out = Vec::new();
        for m in self.materials() {
            out.extend(m.labels(sources));
        }
        for c in &self.cfg.temp_coeffs {
            out.extend(c.labels(sources));
        }
        for (field, key) in [
            ("recoil_ratio", "recoil.pressure_ratio"),
            ("marangoni_gradient_n_mk", "marangoni.gradient"),
            ("plume_coeff_1_m", "plume.absorption_coeff_m_inv"),
            ("cells_z", "field2d.cells"),
            ("cells_r", "field2d.radius_cells"),
            ("step_s", "field2d.step_s"),
        ] {
            out.push(ledger_label(field, key, sources));
        }
        out
    }

    /// Seconds one call to [`StationModel2D::advance_with_input`] advances.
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
    /// layer stack and the thermal state is carried across **by absolute depth
    /// and radius** ([`Field2D::carry_state_from`]), so a melt pool the laser
    /// has already paid for is not thrown away when the joint steps.
    ///
    /// **Model-level only, and a labelled model choice**: the resampling
    /// conserves no enthalpy, and a joint that changes thickness mid-seam is a
    /// scenario the corpus does not weld — the model answers it because a
    /// closed loop has to, not because it was measured. Panics when either
    /// thickness is not a finite positive number.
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
        let mut field = Field2D::new(
            &layers,
            &self.cfg.temp_coeffs,
            self.cfg.cells_z,
            self.cfg.cells_r,
            self.cfg.radius_m,
            self.cfg.ambient_c,
        );
        field.carry_state_from(&self.field);
        self.field = field;
        self.cfg.layers = layers;
        let depth_m = self.cfg.depth_m();
        self.keyhole_m = self.keyhole_m.min(depth_m);
        self.melt_m = self.melt_m.min(depth_m);
        self.isotherm_m = self.isotherm_m.min(depth_m);
    }

    /// The **optical keyhole** depth in µm: what the A-scan of
    /// [`StationModel2D::scan`] shows, clamped to the joint's thickness.
    ///
    /// `0` while the field has not reached the boiling point anywhere — a
    /// conduction-mode pool has no cavity for the OCT beam to look down, and
    /// the model says so rather than reporting the melt depth as a keyhole.
    pub fn depth_um(&self) -> f32 {
        let depth_m = self.cfg.depth_m();
        (self.keyhole_m.min(depth_m) * 1.0e6) as f32
    }

    /// The **melt-pool depth** in µm: the melting-point isotherm on the axis,
    /// i.e. where the latent heat has been paid for.
    pub fn melt_pool_depth_um(&self) -> f32 {
        (self.melt_m * 1.0e6) as f32
    }

    /// The **melt film** below the keyhole in µm: `melt_pool - keyhole`.
    pub fn melt_film_depth_um(&self) -> f32 {
        ((self.melt_m - self.keyhole_m.min(self.cfg.depth_m())).max(0.0) * 1.0e6) as f32
    }

    /// The **melt-pool width** in µm: twice the widest melting-point isotherm of
    /// the disc, i.e. the full width of the pool and not its radius.
    ///
    /// The radial counterpart of [`StationModel2D::melt_pool_depth_um`], and the
    /// number the 1-D column could not produce at all.
    pub fn melt_pool_width_um(&self) -> f32 {
        (2.0 * self.pool_r_m * 1.0e6) as f32
    }

    /// The **keyhole radius** in µm: the widest boiling-point isotherm, i.e. the
    /// mouth of the cavity the OCT beam looks down.
    ///
    /// A different quantity from the melt-pool width (the keyhole sits inside
    /// the pool, never the other way round) and from the keyhole depth: the
    /// model keeps all four apart.
    pub fn keyhole_radius_um(&self) -> f32 {
        (self.keyhole_r_m * 1.0e6) as f32
    }

    /// The recoil pressure the model applies, in Pa — the ledger's
    /// `recoil.pressure_ratio` times the saturated-vapour-pressure scale at the
    /// boiling isotherm (one atmosphere), over the fraction of the beam's
    /// footprint that is at the boiling point.
    ///
    /// **Phenomenological, and a growth drive rather than a load:** the model
    /// does not solve a momentum equation, so the number is not a pressure the
    /// melt pool feels. It scales how fast the modelled keyhole runs toward the
    /// boiling isotherm it just found, which is what "keyhole growth" means at
    /// this order of reduction. Zero while nothing boils; finite always.
    pub fn recoil_pressure_pa(&self) -> f64 {
        self.recoil_pa
    }

    /// A dimensionless spatter-intensity proxy in 0..1, from the keyhole's
    /// instability: zero while the cavity is shallow for its width, rising to
    /// the recoil fraction once the depth-to-radius aspect ratio is twice the
    /// stable value.
    ///
    /// **A flag with a magnitude, not a measured rate.** The corpus prints no
    /// spatter rate for this joint, so the model returns a bounded proxy built
    /// from two labelled quantities (the aspect threshold and the recoil ratio)
    /// and never a count of droplets.
    pub fn spatter_rate(&self) -> f64 {
        self.spatter
    }

    /// Whether the modelled keyhole is **collapsing while deep and narrow for
    /// its width** — the geometry a collapsing cavity traps vapour in, which is
    /// the model's pore flag.
    ///
    /// **Model-level and a labelled threshold**, not a porosity prediction: no
    /// paper in the corpus states an aspect ratio at which this joint pores.
    pub fn pore_risk(&self) -> bool {
        self.collapsing && self.aspect_ratio() >= KEYHOLE_ASPECT_STABLE
    }

    /// Depth-to-radius aspect ratio of the modelled keyhole (0 with no keyhole).
    fn aspect_ratio(&self) -> f64 {
        let radius = self.keyhole_r_m.max(self.field.radial_cell_m());
        if self.keyhole_m <= 0.0 || radius <= 0.0 {
            0.0
        } else {
            self.keyhole_m / radius
        }
    }

    /// Peak temperature of the field in °C — the pool temperature the model
    /// actually solved for, never above the boiling point.
    pub fn temperature_c(&self) -> f64 {
        self.peak_c
    }

    /// Temperature on the axis at `depth_um` below the surface, in °C.
    pub fn temperature_at_um(&self, depth_um: f64) -> f64 {
        self.field.temperature_at_m(depth_um * 1.0e-6)
    }

    /// Temperature at `(depth_um, radius_um)`, in °C.
    pub fn temperature_at_um_radial(&self, depth_um: f64, radius_um: f64) -> f64 {
        self.field
            .temperature_at_zr(depth_um * 1.0e-6, radius_um * 1.0e-6)
    }

    /// The field sampled at `samples` evenly spaced depths from the surface to
    /// the back face, **on the axis**, in °C: the depth-resolved temperature
    /// API, and the same shape as the 1-D station's.
    pub fn temperature_profile_c(&self, samples: usize) -> Vec<f32> {
        self.field.profile_c(samples)
    }

    /// The field sampled at `samples` evenly spaced radii from the axis to the
    /// rim at `depth_um`, in °C: the radial-spread API.
    pub fn radial_profile_c(&self, depth_um: f64, samples: usize) -> Vec<f32> {
        self.field.radial_profile_c(depth_um * 1.0e-6, samples)
    }

    /// Whether the keyhole has left the joint: the boiling-point isotherm
    /// reached the back face, so the depth the model demands is more than the
    /// joint has. The reported depth is clamped to the thickness and this says
    /// the clamp bound — a blow-through is scrap, not a depth.
    pub fn blow_through(&self) -> bool {
        self.blow_through
    }

    /// Whether the melt pool has reached the modelled rim: the one condition
    /// under which the reported width is a mesh artefact rather than a result.
    pub fn pool_at_rim(&self) -> bool {
        self.pool_at_rim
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
        self.cfg.optics.reflectivity(f64::from(self.depth_um()))
    }

    /// The station's state as a report can print it.
    pub fn status(&self) -> StationStatus2D {
        StationStatus2D {
            model: MODEL_NAME_2D,
            time_s: self.time_s,
            power_w: self.power_w,
            speed_mm_s: self.speed_mm_s,
            keyhole_depth_um: f64::from(self.depth_um()),
            melt_pool_depth_um: f64::from(self.melt_pool_depth_um()),
            melt_film_depth_um: f64::from(self.melt_film_depth_um()),
            melt_pool_width_um: f64::from(self.melt_pool_width_um()),
            keyhole_radius_um: f64::from(self.keyhole_radius_um()),
            peak_temperature_c: self.peak_c,
            recoil_pressure_pa: self.recoil_pa,
            spatter_rate: self.spatter,
            pore_risk: self.pore_risk(),
            blow_through: self.blow_through,
            pool_at_rim: self.pool_at_rim,
            joint_um: self.joint_um(),
        }
    }

    /// Advance the station by one control step with `power_w` and
    /// `speed_mm_s`, and return the A-scan of the keyhole it reached.
    ///
    /// This is the plant a depth loop talks to, and the analogue of
    /// `sim::KeyholeModel::advance_with_input`: same inputs, same return, so a
    /// pipeline can swap the empirical map for this model. The step is marched
    /// in implicit sub-steps of at most
    /// [`Station2DConfig::substep_s`], each one tapering the delivered power by
    /// the plume, depositing what is left over the depth the keyhole has
    /// already opened, refreshing the disc at `v / L_adv`, solving the field,
    /// and moving the keyhole toward the boiling isotherm it finds.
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
        let (nz, nr) = (self.cfg.cells_z, self.cfg.cells_r);
        let deposition_radius_m = self.cfg.deposition_radius_m;
        let local_deposition_radius_m =
            deposition_radius_m + self.cfg.beam_divergence_m_per_m * self.keyhole_m;
        let advection_length_m = self.cfg.advection_length_m;
        let growth_speed_m_s = self.cfg.growth_speed_m_s;
        let collapse_time_s = self.cfg.collapse_time_s;
        let recoil_ratio = self.cfg.recoil_ratio;
        let marangoni = self.cfg.marangoni_gradient_n_mk;
        let plume_coeff_1_m = self.cfg.plume_coeff_1_m;
        let depth_m = self.cfg.depth_m();
        // The keyhole deepens the deposition as it opens: the absorbed power is
        // spread over max(current depth, deposition radius), which is why the
        // source follows the cavity instead of heating the surface alone.
        let scale_m = self.keyhole_m.max(local_deposition_radius_m);
        // The plume's path-length taper: the deeper the cavity the beam has
        // traversed, the less of the delivered power reaches the workpiece. A
        // taper on the path only — never on top of an absorptivity that already
        // includes it (design note §23.1).
        let attenuation = (-plume_coeff_1_m * self.keyhole_m).exp();
        let incidence = self.cfg.beam_incidence_rad.cos().max(0.0);
        let abs0 = self.field.absorptivities();
        let mut abs_t = vec![0.0f64; nz * nr];
        for i in 0..nz {
            for j in 0..nr {
                let t_c = self.field.temperature_c(i, j).unwrap_or(self.cfg.ambient_c);
                let factor = (1.0 + self.cfg.absorptivity_temp_coeff_1_k
                    * (t_c - COEFFICIENT_REFERENCE_C))
                    .max(0.0);
                abs_t[i * nr + j] = abs0[i * nr + j] * factor;
            }
        }
        let source = deposition_w_m3_2d(
            power_w * attenuation * incidence,
            local_deposition_radius_m,
            scale_m,
            self.field.cell_m(),
            self.field.radial_cell_m(),
            nz,
            nr,
            &abs_t,
        );
        // The lateral refresh of the moving source: v / L_adv.
        let refresh = (speed_mm_s * 1.0e-3) / advection_length_m;
        let diag = self
            .field
            .step_implicit(dt_s, &source, refresh, marangoni);
        self.vapour_w = diag.vapour_energy_j / dt_s;
        self.peak_c = self.field.max_temperature_c();
        self.melt_m = self.field.melt_front_m();
        self.pool_r_m = self.field.melt_pool_radius_m();
        self.keyhole_r_m = self.field.keyhole_radius_m();
        self.pool_at_rim = self.field.pool_at_rim();
        // The recoil pressure over the fraction of the beam's footprint that is
        // actually at the boiling point: zero for a conduction-mode pool.
        let footprint = (self.keyhole_r_m / deposition_radius_m).clamp(0.0, 1.0);
        self.recoil_pa = recoil_ratio * ATMOSPHERIC_PRESSURE_PA * footprint * footprint;
        // The keyhole is the boiling isotherm, and it moves at a finite rate:
        // growth is limited by the front's speed into fresh material *driven by
        // the recoil pressure*, collapse by the capillary time. That lag is the
        // plant's memory.
        let target = self.field.keyhole_front_m();
        self.isotherm_m = target;
        let drive = 1.0 + self.recoil_pa / ATMOSPHERIC_PRESSURE_PA;
        let tau = if target > self.keyhole_m {
            (target / (growth_speed_m_s * drive)).max(collapse_time_s)
        } else {
            collapse_time_s
        };
        let a = (dt_s / tau).clamp(0.0, 1.0);
        self.keyhole_m += (target - self.keyhole_m) * a;
        self.collapsing = self.keyhole_m > target + 1e-9;
        // The joint's thickness clamps the depth; the clamp binding is the
        // blow-through, reported as such rather than as a depth.
        self.blow_through = target >= depth_m;
        self.keyhole_m = self.keyhole_m.clamp(0.0, depth_m);
        // Spatter: a keyhole that is deep for its width is the textbook
        // instability, and the recoil pressure is what feeds it.
        let aspect = self.aspect_ratio();
        let unstable = (aspect / KEYHOLE_ASPECT_STABLE - 1.0).clamp(0.0, 1.0);
        self.spatter = (unstable * self.recoil_pa / ATMOSPHERIC_PRESSURE_PA).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beam_incidence_angle_changes_the_modelled_depth() {
        let sources = Sources::load();
        let mut normal = StationModel2D::new(Station2DConfig::alcu_tab(&sources));
        normal.advance_for_s(800.0, 175.0, 0.020);
        let mut tilted_cfg = Station2DConfig::alcu_tab(&sources);
        tilted_cfg.beam_incidence_rad = PI / 3.0;
        let mut tilted = StationModel2D::new(tilted_cfg);
        tilted.advance_for_s(800.0, 175.0, 0.020);
        assert!(
            tilted.depth_um() < normal.depth_um(),
            "a non-zero incidence angle must reduce the modelled keyhole depth"
        );
        assert_eq!(normal.config().incidence_factor(), 1.0);
        assert!((tilted.config().incidence_factor() - 0.5).abs() < 1.0e-12);
    }

    #[test]
    fn absorptivity_temp_coeff_changes_the_modelled_melt_pool() {
        let sources = Sources::load();
        let mut cfg = Station2DConfig::alcu_tab(&sources);
        let mut hot = StationModel2D::new(cfg.clone());
        hot.advance_for_s(800.0, 175.0, 0.020);
        cfg.absorptivity_temp_coeff_1_k = 0.0;
        let mut cold = StationModel2D::new(cfg);
        cold.advance_for_s(800.0, 175.0, 0.020);
        assert!(
            hot.melt_pool_depth_um() != cold.melt_pool_depth_um(),
            "the temperature-dependent absorptivity must change the modelled melt-pool depth"
        );
    }

    #[test]
    fn beam_divergence_changes_the_modelled_source_footprint() {
        let sources = Sources::load();
        let mut cfg = Station2DConfig::alcu_tab(&sources);
        let mut divergent = StationModel2D::new(cfg.clone());
        divergent.advance_for_s(800.0, 175.0, 0.020);
        cfg.beam_divergence_m_per_m = 0.0;
        let mut focused = StationModel2D::new(cfg);
        focused.advance_for_s(800.0, 175.0, 0.020);
        assert!(
            divergent.melt_pool_depth_um() != focused.melt_pool_depth_um(),
            "the divergence term must change the modelled melt-pool depth"
        );
    }
}
