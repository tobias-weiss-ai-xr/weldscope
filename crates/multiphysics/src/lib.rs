//! `multiphysics`: the reduced-order physical core of the WeldScope station.
//!
//! **Model-level only.** This crate is a *reduced-order physical model*: a 1-D
//! depth-resolved thermal field, a melt front with its latent-heat sink, an
//! optical keyhole and the melt film below it, and the synthetic A-scan the OCT
//! chain observes. It is **not** a validated CFD/FEA simulation, not a weld
//! recipe, not silicon, not real sensor data, and it **predicts no weld
//! penetration**. It shares with a CFD solver the *shape* of the energy balance
//! and the phase change — nothing more. See `docs/plan-multiphysics.md` and
//! `docs/design-fpga-ai.md` §21 for what is adopted, what is not, and why.
//!
//! # What is in here
//!
//! | Module | What it models |
//! |---|---|
//! | [`material`] | the Al/Cu constants, every one with a provenance label |
//! | [`thermal`] | the 1-D field, backward Euler, latent-heat phase change, melt front |
//! | [`field2d`] | the 2-D axisymmetric field, ADI, `k(T)`/`cp(T)`, radial melt spread |
//! | [`keyhole`] | the optical keyhole and its synthetic A-scan |
//! | [`station`] | [`StationModel`]: all of it behind one plant API |
//! | [`station2d`] | [`StationModel2D`]: the axisymmetric station, recoil, plume, spatter |
//!
//! # The API a pipeline uses
//!
//! ```
//! use multiphysics::StationModel;
//!
//! let mut station = StationModel::alcu_tab();
//! // One control step at the delivered power and the seam's travel speed: the
//! // model deepens with power, shallows with speed, and clamps at the joint.
//! let scan = station.advance_with_input(800.0, 175.0);
//! assert_eq!(scan.len(), 1024);
//! assert!(scan.iter().all(|s| s.is_finite() && *s >= 0.0));
//! // Two depths, on purpose: the OCT observes the keyhole, not the melt pool.
//! let keyhole_um = station.depth_um();
//! let melt_um = station.melt_pool_depth_um();
//! let film_um = station.melt_film_depth_um();
//! assert!(keyhole_um >= 0.0 && melt_um >= keyhole_um && film_um >= 0.0);
//! // Depth-resolved temperature, finite everywhere.
//! assert!(station.temperature_profile_c(32).iter().all(|t| t.is_finite()));
//! assert!(!station.blow_through());
//! ```
//!
//! The 1-D chain above is the **column**. `docs/plan-multiphysics2d.md` takes
//! the next step and [`StationModel2D`] is it: a depth x radius
//! (`z` x `r`) **axisymmetric** field with the ledger's four labelled 2-D terms
//! on top — temperature-dependent conductivity and specific heat, a
//! phenomenological recoil pressure that drives the keyhole's growth, a
//! Marangoni-like radial melt spread that widens the pool and never drives the
//! depth, and a Beer-Lambert plume attenuation of the delivered power.
//!
//! ```
//! use multiphysics::StationModel2D;
//!
//! let mut station = StationModel2D::alcu_tab();
//! // Same plant API as the 1-D model, so a pipeline can swap one for the other.
//! let scan = station.advance_with_input(1_200.0, 175.0);
//! assert!(scan.iter().all(|s| s.is_finite() && *s >= 0.0));
//! // Four separate quantities, never one reported as another: the keyhole
//! // depth the OCT sees, the melt-pool depth, the pool's *width* and the
//! // keyhole *radius*.
//! let depth_um = station.depth_um();
//! let width_um = station.melt_pool_width_um();
//! assert!(width_um >= 2.0 * station.keyhole_radius_um());
//! assert!(station.melt_pool_depth_um() >= depth_um);
//! // The three phenomenological terms: finite, non-negative, and labelled.
//! assert!(station.recoil_pressure_pa().is_finite() && station.recoil_pressure_pa() >= 0.0);
//! assert!((0.0..=1.0).contains(&station.spatter_rate()));
//! assert!(station.temperature_profile_c(32).iter().all(|t| t.is_finite()));
//! assert!(station.radial_profile_c(0.0, 16).iter().all(|t| t.is_finite()));
//! assert!(!station.blow_through());
//! ```
//!
//! **Still model-level, and less than it looks.** Adding a dimension added
//! labelled assumptions, not evidence: the mesh is not converged (no mesh study
//! is claimed), `k(T)` is a clamped linear slope and not a property table, the
//! recoil pressure is a ratio of one atmosphere rather than a vapour-pressure
//! law, and the Marangoni term is an inertial stress balance because the ledger
//! carries no viscosity. It is **not** a validated CFD/FEA simulation, it is not
//! anchored on any measured cross-section, and it predicts no weld penetration.
//!
//! # Where every number comes from
//!
//! `config/sources.json` is the only place a number enters the model, read
//! through [`sim::Sources`] and failing closed when an entry is missing. The
//! whole material and optical set is `kind: assumption`, because the embedded
//! 60-paper corpus is silent on material properties — [`Material::labels`]
//! returns that provenance with the numbers. Two constants are **not** in the
//! ledger (the boiling point and the solidification half-width) and are
//! labelled in-crate model choices instead of being dressed up as sourced.
//!
//! # What it may and may not say
//!
//! It may say that, with these labelled constants and this energy balance, more
//! power deepens the modelled melt and keyhole, more speed shallows them, a thin
//! joint clamps the depth and a thick one does not, and the fields stay finite.
//! It may **not** say that the model is validated, that any figure is a measured
//! material property, or that the OCT depth equals the melt-pool depth.

#![forbid(unsafe_code)]
// probe

pub mod field2d;
pub mod keyhole;
pub mod material;
pub mod station;
pub mod station2d;
pub mod thermal;

pub use field2d::{
    deposition_w_m3_2d, ledger_label, Field2D, LinearTempCoeffs, StepDiagnostics2D,
    ATMOSPHERIC_PRESSURE_PA, K_FACTOR_FLOOR, MARANGONI_ENHANCEMENT_MAX,
};
pub use keyhole::{is_valid_scan, peak_bin, KeyholeOptics};
pub use material::{ConstantLabel, Material, MUSHY_HALF_WIDTH_C};
pub use station::{StationConfig, StationModel, StationStatus, MODEL_NAME};
pub use station2d::{
    Station2DConfig, StationModel2D, StationStatus2D, MODEL_NAME_2D,
};
pub use thermal::{
    deposition_w_m3, liquid_fraction, solve_tridiagonal, Layer, StepDiagnostics, ThermalField,
};

/// The one-line disclaimer every consumer should carry: this is a reduced-order
/// physical model, not a validated simulation, and it predicts no penetration.
pub const DISCLAIMER: &str = "Reduced-order physical model, model-level and synthetic: \
                              not a validated CFD/FEA simulation, not a weld recipe, \
                              not real sensor data, and no predicted weld penetration.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crate_exports_the_whole_chain() {
        let station = StationModel::alcu_tab();
        assert_eq!(station.materials().len(), 2);
        assert!(station.field().cells() >= ThermalField::MIN_CELLS);
        assert!(!DISCLAIMER.is_empty());
        assert!(DISCLAIMER.contains("no predicted weld penetration"));
        let optics = KeyholeOptics::new(64, 4.0);
        assert_eq!(optics.bins(), 64);
        assert!(peak_bin(&[0.0, 2.0, 1.0]).is_some());
        assert!(is_valid_scan(&[0.0, 1.0], 2));
        assert!(!is_valid_scan(&[-1.0], 1));
        assert!(!is_valid_scan(&[f32::NAN], 1));
    }
}
