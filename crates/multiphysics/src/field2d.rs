//! The 2-D **axisymmetric** thermal field: depth `z` x radius `r`, its phase
//! change and its melt front.
//!
//! **Reduced order, and deliberately so.** [`Field2D`] resolves one column of
//! the workpiece into a *disc*: `cells_z` cells in depth over the joint's
//! thickness and `cells_r` cells in radius out to a modelled rim, cell-centred
//! temperatures in °C, the two partners' constants from [`crate::Material`].
//! What it solves is the heat equation in cylindrical coordinates with a phase
//! change and the four labelled terms the ledger carries for it:
//!
//! ```text
//! rho cp dT/dt = (1/r) d/dr( k_r r dT/dr ) + d/dz( k dT/dz ) + q(r,z)
//!                                           ^^^^^^^^^^^^^^
//!                     radial conduction, with the Marangoni-like melt spread
//!                     as an *enhancement of the radial conductivity only*
//!                 - rho cp (v/L_adv) (T - T_amb)      (see below)
//! ```
//!
//! * **The scheme is alternating direction implicit (Peaceman-Rachford)**, i.e.
//!   two half-steps of `dt/2`, the first implicit in `r` and explicit in `z`,
//!   the second the other way round. Each half-step is a set of tridiagonal
//!   solves (the Thomas algorithm of [`crate::thermal::solve_tridiagonal`],
//!   written in-crate, no dependency), so a 64 x 32 field costs 96 short
//!   solves per step and stays cheap enough to live inside a control loop.
//!   There is no CFL condition to respect, which is why
//!   [`Field2D::max_explicit_dt_s`] exists only as a *measurement*: a test
//!   drives the ADI update at ten times that limit and the field stays finite.
//! * **`k(T)` and `cp(T)` are the ledger's linear coefficients**, frozen at the
//!   temperature each cell had when the step began (a lagged evaluation: the
//!   scheme is linear inside a step, which is what the stability statement
//!   rests on). A linear `k(T)` carried to the boiling point goes negative —
//!   the design note says so itself — so the factor is clamped at
//!   [`K_FACTOR_FLOOR`], and `cp(T)` at [`CP_FACTOR_FLOOR`].
//! * **The phase change is the same enthalpy projection the 1-D field uses**
//!   ([`crate::thermal::enthalpy_state`]): each cell carries a liquid
//!   fraction, and after the solve its enthalpy `h = cp (T - T_amb) + L f` is
//!   split back into a temperature and a fraction over the solidification
//!   interval, so the latent heat is paid for exactly, per cell, in both
//!   directions.
//! * **Above the boiling point the material is a vapour cavity, not a hotter
//!   solid**: the solved temperature is clamped at `Tb` and the energy the
//!   clamp removed comes back as [`StepDiagnostics2D::vapour_energy_j`]. That
//!   is the model's keyhole.
//! * **The Marangoni term is a radial transport term and nothing else.** The
//!   surface-tension stress scale is `|dgamma/dT| |dT/dr|` (the ledger's
//!   `marangoni.gradient` times the solved radial gradient), the melt-spread
//!   velocity scale is `u = sqrt(stress / rho)` — an *inertial* balance, a
//!   labelled model choice, because the ledger carries no viscosity — and the
//!   term enters as an enhancement `1 + Ma` of the **radial** face
//!   conductivity only, with `Ma = u r_pool / alpha` capped at
//!   [`MARANGONI_ENHANCEMENT_MAX`] and weighted by the cell's liquid fraction.
//!   Because it multiplies the radial conductivity and never the axial one it
//!   widens the pool and cannot drive the depth: that is the whole content of
//!   "a labelled radial transport term", and it is phenomenological, not solved.
//! * **The lateral refresh is the reduction that keeps this 2-D.** A moving
//!   source is not axisymmetric; in a disc model the heat the scan carries away
//!   appears as a relaxation toward ambient at rate `v / L_adv`, exactly as in
//!   the 1-D column. It is why a faster scan heats a thinner layer.
//!
//! Four faces, four boundary conditions: the top face is adiabatic (the laser
//! is the volumetric source `q`, not a surface flux), the back face is adiabatic
//! too (the model resolves neither the backing nor the clamp), the axis `r = 0`
//! is the symmetry plane, and the rim `r = R` is held at ambient: the disc is a
//!   local patch of a much larger part, and the workpiece a few hundred
//!   micrometres out is neither melting nor boiling. The lateral loss of the
//!   *scan* is not the rim's job — it is the refresh term below.
//!   [`Field2D::pool_at_rim`] reports a pool that has reached the rim anyway,
//!   because a pool touching its own boundary is a mesh artefact, not a result.
//!
//! **Model-level only:** no Navier-Stokes melt flow, no VOF free surface, no
//! recoil pressure inside the field (the station applies it to the keyhole it
//! observes, see [`crate::station2d`]), no measured material data, and no
//! predicted weld penetration anywhere in it.

use serde::Serialize;

use sim::Sources;

use crate::material::{ledger_kinds, ConstantLabel};
use crate::thermal::{enthalpy_state, solve_tridiagonal, Layer};

/// Standard atmosphere in Pa.
///
/// **A physical constant, not a ledger entry and not a model choice**: the
/// boiling point of a metal at ambient pressure *is* the temperature at which
/// its vapour pressure equals one atmosphere, so the recoil-pressure scale at
/// the boiling isotherm is this number and nothing else. The ledger's
/// `recoil.pressure_ratio` is the fraction of it the model applies
/// ([`crate::station2d::StationModel2D::recoil_pressure_pa`]).
pub const ATMOSPHERIC_PRESSURE_PA: f64 = 101_325.0;

/// Floor of the linear `k(T)` factor.
///
/// **An in-crate model choice.** `k(T) = k * (1 + k_temp_coeff (T - 20 degC))`
/// with the ledger's `-5e-4 /K` goes through zero at 2020 degC and negative
/// beyond it; liquid aluminium's conductivity is of the order of tens of
/// W/(m K), not zero and not negative. The factor is therefore floored at a
/// quarter of the room-temperature value: the coefficient is a small-signal
/// slope, not a property table, and this says so instead of pretending.
pub const K_FACTOR_FLOOR: f64 = 0.25;

/// Floor of the linear `cp(T)` factor, for the same reason as
/// [`K_FACTOR_FLOOR`]: a negative heat capacity is not a material.
pub const CP_FACTOR_FLOOR: f64 = 0.5;

/// The reference temperature the ledger states its `k_temp_coeff` and
/// `cp_temp_coeff` against: 20 degC.
pub const COEFFICIENT_REFERENCE_C: f64 = 20.0;

/// Cap on the Marangoni enhancement of the radial conductivity.
///
/// **An in-crate model choice, and a numerical one.** With the ledger's
/// `1e-4 N/(m K)` and a pool of a few hundred micrometres the inertial
/// velocity scale gives `Ma` in the tens; an unbounded enhancement would make
/// the radial operator dominate the step for a term no paper in the corpus
/// quantifies. The cap keeps the term a *labelled* widening and the matrix
/// well conditioned, and no value of it is claimed to be measured.
pub const MARANGONI_ENHANCEMENT_MAX: f64 = 1.0;

/// The temperature coefficients of one material: the ledger's two linear
/// slopes, and the keys they came from.
///
/// Separate from [`crate::Material`] on purpose: the 1-D field of
/// [`crate::thermal`] holds `k` and `cp` constant (that is what keeps its
/// column explicit and stable) and must not change behaviour because a 2-D
/// field learned about `k(T)`. Every number here is a ledger entry, read
/// through [`sim::Sources`] so a missing one is a panic that names the key.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinearTempCoeffs {
    /// `k_temp_coeff` in 1/K: `k(T) = k * (1 + k_temp_coeff (T - 20 degC))`.
    pub k_temp_coeff_1_k: f64,
    /// `cp_temp_coeff` in 1/K: `cp(T) = cp * (1 + cp_temp_coeff (T - 20 degC))`.
    pub cp_temp_coeff_1_k: f64,
    /// Ledger key behind `k_temp_coeff_1_k`.
    pub k_key: String,
    /// Ledger key behind `cp_temp_coeff_1_k`.
    pub cp_key: String,
}

impl LinearTempCoeffs {
    /// The coefficients of `material`, read from the ledger.
    ///
    /// The keys are derived from the ones the material already carries
    /// (`material.al.k_w_mk` -> `material.al.k_temp_coeff`), so a partner added
    /// to the ledger cannot end up with another partner's slope. Panics naming
    /// the first absent key.
    pub fn for_material(
        material: &crate::material::Material,
        sources: &Sources,
    ) -> LinearTempCoeffs {
        let k_key = material.sources.k.replace("k_w_mk", "k_temp_coeff");
        let cp_key = material.sources.cp.replace("cp_j_kgk", "cp_temp_coeff");
        LinearTempCoeffs {
            k_temp_coeff_1_k: sources.value(&k_key),
            cp_temp_coeff_1_k: sources.value(&cp_key),
            k_key,
            cp_key,
        }
    }

    /// The conductivity factor `k(T) / k` at `t_c`, floored at
    /// [`K_FACTOR_FLOOR`] so it can never reach zero or change sign.
    pub fn k_factor(&self, t_c: f64) -> f64 {
        (1.0 + self.k_temp_coeff_1_k * (t_c - COEFFICIENT_REFERENCE_C)).max(K_FACTOR_FLOOR)
    }

    /// The specific-heat factor `cp(T) / cp` at `t_c`, floored at
    /// [`CP_FACTOR_FLOOR`].
    pub fn cp_factor(&self, t_c: f64) -> f64 {
        (1.0 + self.cp_temp_coeff_1_k * (t_c - COEFFICIENT_REFERENCE_C)).max(CP_FACTOR_FLOOR)
    }

    /// Both coefficients with their provenance, in field order: two more
    /// labels a report can print next to the material set.
    pub fn labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        vec![
            ledger_label("k_temp_coeff_1_k", &self.k_key, sources),
            ledger_label("cp_temp_coeff_1_k", &self.cp_key, sources),
        ]
    }
}

/// One ledger entry as a [`ConstantLabel`], with the ledger's own `kind`, `unit`
/// and text.
///
/// The 2-D terms are read by key and not through [`crate::Material`], so this is
/// how they too arrive at a report with their label attached — a number without
/// its provenance is the one thing this crate refuses to produce.
pub fn ledger_label(field: &'static str, key: &str, sources: &Sources) -> ConstantLabel {
    let kind = ledger_kinds().get(key).cloned().unwrap_or_default();
    ConstantLabel {
        field,
        value: sources.value(key),
        unit: sources.unit(key).unwrap_or("").to_string(),
        kind,
        key: key.to_string(),
        note: sources.note(key).unwrap_or("").to_string(),
    }
}

/// What one implicit step reports back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepDiagnostics2D {
    /// Energy the boiling clamp removed, in J: the vaporisation loss the model
    /// counts but does not resolve.
    pub vapour_energy_j: f64,
    /// How many cells are fully liquid after the step.
    pub melted_cells: usize,
    /// Largest cell temperature before the boiling clamp, in °C.
    pub unclamped_peak_c: f64,
    /// The largest Marangoni enhancement the step applied to a radial face
    /// (`1.0` when the term is off or nothing is liquid).
    pub marangoni_enhancement: f64,
    /// Radius of the melting-point isotherm after the step, in metres.
    pub melt_pool_radius_m: f64,
    /// Radius of the boiling-point isotherm after the step, in metres.
    pub keyhole_radius_m: f64,
}

/// The 2-D axisymmetric thermal field.
///
/// Cell `(i, j)` is the `i`-th depth cell and the `j`-th radial cell, stored
/// row-major at `i * cells_r + j`.
#[derive(Clone, Debug, PartialEq)]
pub struct Field2D {
    nz: usize,
    nr: usize,
    dz_m: f64,
    dr_m: f64,
    depth_m: f64,
    radius_m: f64,
    ambient_c: f64,
    /// Cell-centred temperature in °C, row-major.
    t_c: Vec<f64>,
    /// Liquid fraction per cell, 0..1.
    liquid: Vec<f64>,
    // Per-cell constants (fixed for the life of the field).
    rho: Vec<f64>,
    k0: Vec<f64>,
    cp0: Vec<f64>,
    k_coeff: Vec<f64>,
    cp_coeff: Vec<f64>,
    melting_c: Vec<f64>,
    boiling_c: Vec<f64>,
    latent_j_kg: Vec<f64>,
    absorptivity: Vec<f64>,
    /// Annulus area `2 pi r_j dr` of each radial cell, in m².
    area_m2: Vec<f64>,
    // Frozen per step: the properties the step is linear in.
    k_frozen: Vec<f64>,
    cp_frozen: Vec<f64>,
    rho_cp: Vec<f64>,
    /// Marangoni enhancement per cell (already weighted by the liquid fraction).
    enhancement: Vec<f64>,
    /// Outward radial face conductance per unit volume, `1/s`-scaled by
    /// `rho cp`; the last radial cell's is the Dirichlet rim.
    kr: Vec<f64>,
    /// Outward axial face conductance per unit volume; the last depth cell's is
    /// zero (adiabatic back face).
    kz: Vec<f64>,
    // ADI scratch: half-step result, new temperatures, and one tridiagonal.
    t_half: Vec<f64>,
    t_next: Vec<f64>,
    sub: Vec<f64>,
    diag: Vec<f64>,
    sup: Vec<f64>,
    rhs: Vec<f64>,
}

impl Field2D {
    /// Smallest depth cell count the field accepts.
    pub const MIN_CELLS_Z: usize = 8;
    /// Smallest radial cell count the field accepts.
    pub const MIN_CELLS_R: usize = 4;

    /// Build a field of `cells_z` depth cells by `cells_r` radial cells over
    /// the layers' total thickness and out to `radius_m`, everywhere at
    /// `ambient_c`. `coeffs` carries one [`LinearTempCoeffs`] per layer.
    ///
    /// Panics when a layer or a coefficient set is missing or mismatched, when
    /// either cell count is below its minimum, or when a thickness or the
    /// radius is not a finite positive number: a field that cannot resolve its
    /// own phase change is not built.
    pub fn new(
        layers: &[Layer],
        coeffs: &[LinearTempCoeffs],
        cells_z: usize,
        cells_r: usize,
        radius_m: f64,
        ambient_c: f64,
    ) -> Field2D {
        assert!(!layers.is_empty(), "the field needs at least one layer");
        assert_eq!(
            coeffs.len(),
            layers.len(),
            "one set of temperature coefficients per layer"
        );
        assert!(
            cells_z >= Self::MIN_CELLS_Z,
            "the field needs at least {} depth cells",
            Self::MIN_CELLS_Z
        );
        assert!(
            cells_r >= Self::MIN_CELLS_R,
            "the field needs at least {} radial cells",
            Self::MIN_CELLS_R
        );
        assert!(
            radius_m.is_finite() && radius_m > 0.0,
            "the modelled radius must be positive, got {radius_m}"
        );
        let depth_m: f64 = layers.iter().map(|l| l.thickness_m).sum();
        assert!(
            depth_m.is_finite() && depth_m > 0.0,
            "the joint must be thicker than zero"
        );
        for l in layers {
            assert!(
                l.thickness_m.is_finite() && l.thickness_m > 0.0,
                "a layer must be positive"
            );
        }
        let cells = cells_z * cells_r;
        let mut f = Field2D {
            nz: cells_z,
            nr: cells_r,
            dz_m: depth_m / cells_z as f64,
            dr_m: radius_m / cells_r as f64,
            depth_m,
            radius_m,
            ambient_c,
            t_c: vec![ambient_c; cells],
            liquid: vec![0.0; cells],
            rho: vec![0.0; cells],
            k0: vec![0.0; cells],
            cp0: vec![0.0; cells],
            k_coeff: vec![0.0; cells],
            cp_coeff: vec![0.0; cells],
            melting_c: vec![0.0; cells],
            boiling_c: vec![0.0; cells],
            latent_j_kg: vec![0.0; cells],
            absorptivity: vec![0.0; cells],
            area_m2: vec![0.0; cells_r],
            k_frozen: vec![0.0; cells],
            cp_frozen: vec![0.0; cells],
            rho_cp: vec![0.0; cells],
            enhancement: vec![0.0; cells],
            kr: vec![0.0; cells],
            kz: vec![0.0; cells],
            t_half: vec![ambient_c; cells],
            t_next: vec![ambient_c; cells],
            sub: vec![0.0; cells_r.max(cells_z)],
            diag: vec![1.0; cells_r.max(cells_z)],
            sup: vec![0.0; cells_r.max(cells_z)],
            rhs: vec![0.0; cells_r.max(cells_z)],
        };
        // Cumulative depth of every layer boundary, so a cell centre finds its
        // layer by a walk rather than by comparing against a thickness that may
        // not divide the grid.
        let mut bounds = Vec::with_capacity(layers.len() + 1);
        let mut acc = 0.0f64;
        bounds.push(0.0);
        for l in layers {
            acc += l.thickness_m;
            bounds.push(acc);
        }
        for i in 0..cells_z {
            let centre = (i as f64 + 0.5) * f.dz_m;
            let mut li = layers.len() - 1;
            for (b, edge) in bounds.iter().enumerate().skip(1) {
                if centre < *edge {
                    li = b - 1;
                    break;
                }
            }
            let m = &layers[li].material;
            let c = &coeffs[li];
            for j in 0..cells_r {
                let k = i * cells_r + j;
                f.rho[k] = m.rho_kg_m3;
                f.k0[k] = m.k_w_mk;
                f.cp0[k] = m.cp_j_kgk;
                f.k_coeff[k] = c.k_temp_coeff_1_k;
                f.cp_coeff[k] = c.cp_temp_coeff_1_k;
                f.melting_c[k] = m.melting_c;
                f.boiling_c[k] = m.boiling_c;
                f.latent_j_kg[k] = m.latent_j_kg;
                f.absorptivity[k] = m.absorptivity;
            }
        }
        // The annulus each radial cell occupies: the axis cell is a disc, and
        // 2 pi r_j dr is the mid-surface approximation of the exact annulus
        // (exact for the area, since (r+dr/2)^2 - (r-dr/2)^2 = 2 r dr).
        for j in 0..cells_r {
            let r = (j as f64 + 0.5) * f.dr_m;
            f.area_m2[j] = 2.0 * std::f64::consts::PI * r * f.dr_m;
        }
        f
    }

    /// Depth cells.
    pub fn cells_z(&self) -> usize {
        self.nz
    }

    /// Radial cells.
    pub fn cells_r(&self) -> usize {
        self.nr
    }

    /// Total cells (`cells_z * cells_r`).
    pub fn cells(&self) -> usize {
        self.nz * self.nr
    }

    /// Depth cell size in metres.
    pub fn cell_m(&self) -> f64 {
        self.dz_m
    }

    /// Radial cell size in metres.
    pub fn radial_cell_m(&self) -> f64 {
        self.dr_m
    }

    /// Depth the field covers, in metres: the joint's total thickness.
    pub fn depth_m(&self) -> f64 {
        self.depth_m
    }

    /// Radius the field covers, in metres: the modelled disc's rim.
    pub fn radius_m(&self) -> f64 {
        self.radius_m
    }

    /// Ambient temperature the field started from, in °C.
    pub fn ambient_c(&self) -> f64 {
        self.ambient_c
    }

    /// Temperature of cell `(i, j)` in °C, or `None` out of range.
    pub fn temperature_c(&self, i: usize, j: usize) -> Option<f64> {
        if i >= self.nz || j >= self.nr {
            return None;
        }
        self.t_c.get(i * self.nr + j).copied()
    }

    /// Liquid fraction of cell `(i, j)` in 0..1, or `None` out of range.
    pub fn liquid_fraction(&self, i: usize, j: usize) -> Option<f64> {
        if i >= self.nz || j >= self.nr {
            return None;
        }
        self.liquid.get(i * self.nr + j).copied()
    }

    /// Frozen conductivity of cell `(i, j)` — `k(T)` as the last step saw it,
    /// in W/(m K), or `None` out of range.
    pub fn conductivity_w_mk(&self, i: usize, j: usize) -> Option<f64> {
        if i >= self.nz || j >= self.nr {
            return None;
        }
        self.k_frozen.get(i * self.nr + j).copied()
    }

    /// Every cell's absorptivity, in row-major order: the per-cell weights the
    /// deposition applies to the incident power.
    pub fn absorptivities(&self) -> &[f64] {
        &self.absorptivity
    }

    /// Peak temperature of the field, in °C.
    pub fn max_temperature_c(&self) -> f64 {
        self.t_c.iter().cloned().fold(f64::MIN, f64::max)
    }

    /// Temperature on the axis at depth `z_m` in metres, interpolated between
    /// cell centres and clamped to the field's faces.
    pub fn temperature_at_m(&self, z_m: f64) -> f64 {
        self.temperature_at_zr(z_m, 0.0)
    }

    /// Temperature at `(z_m, r_m)`, bilinear between the four surrounding cell
    /// centres and clamped to the field's faces: the sampling a report or a
    /// re-gridded joint needs.
    pub fn temperature_at_zr(&self, z_m: f64, r_m: f64) -> f64 {
        bilinear(
            &self.t_c,
            self.nz,
            self.nr,
            self.dz_m,
            self.dr_m,
            z_m,
            r_m,
            self.ambient_c,
        )
    }

    /// Liquid fraction at `(z_m, r_m)`, bilinear like
    /// [`Field2D::temperature_at_zr`].
    pub fn liquid_fraction_at_zr(&self, z_m: f64, r_m: f64) -> f64 {
        bilinear(
            &self.liquid,
            self.nz,
            self.nr,
            self.dz_m,
            self.dr_m,
            z_m,
            r_m,
            0.0,
        )
    }

    /// The field sampled at `samples` evenly spaced depths from the surface to
    /// the back face, **on the axis**, in °C: the depth-resolved temperature
    /// API, and the same shape as [`crate::thermal::ThermalField::profile_c`].
    pub fn profile_c(&self, samples: usize) -> Vec<f32> {
        if samples == 0 {
            return Vec::new();
        }
        if samples == 1 {
            return vec![self.temperature_at_m(0.0) as f32];
        }
        (0..samples)
            .map(|i| {
                let z = self.depth_m * i as f64 / (samples as f64 - 1.0);
                self.temperature_at_m(z) as f32
            })
            .collect()
    }

    /// The field sampled at `samples` evenly spaced radii from the axis to the
    /// rim, at depth `z_m`, in °C: the radial-spread API. A profile that does
    /// not fall from the axis outward is not a radial spread.
    pub fn radial_profile_c(&self, z_m: f64, samples: usize) -> Vec<f32> {
        if samples == 0 {
            return Vec::new();
        }
        if samples == 1 {
            return vec![self.temperature_at_zr(z_m, 0.0) as f32];
        }
        (0..samples)
            .map(|j| {
                let r = self.radius_m * j as f64 / (samples as f64 - 1.0);
                self.temperature_at_zr(z_m, r) as f32
            })
            .collect()
    }

    /// Depth at which the axis column first falls below `temperature_c`, in
    /// metres, walking from the surface down.
    ///
    /// `0.0` when the surface is already colder, and the field's full depth
    /// when no cell is colder — the isotherm has left the joint.
    pub fn isotherm_depth_m(&self, temperature_c: f64) -> f64 {
        self.axis_front(|_k| temperature_c)
    }

    /// Depth of the melt front in metres: where the axis column reaches the
    /// *melting point of the cell it is in*, i.e. the deepest liquid material
    /// on the axis.
    pub fn melt_front_m(&self) -> f64 {
        self.axis_front(|k| self.melting_c[k])
    }

    /// Depth of the keyhole in metres: where the axis column reaches the
    /// boiling point of the material at that depth.
    ///
    /// `0.0` while nothing boils (a conduction-mode pool has no cavity), the
    /// field's full depth when every cell does — the blow-through condition.
    pub fn keyhole_front_m(&self) -> f64 {
        self.axis_front(|k| self.boiling_c[k])
    }

    /// Walk the axis column (`j = 0`) and interpolate the front of `target`.
    fn axis_front(&self, target: impl Fn(usize) -> f64) -> f64 {
        if self.nz == 0 || self.t_c[0] < target(0) {
            return 0.0;
        }
        for i in 1..self.nz {
            let k = i * self.nr;
            if self.t_c[k] < target(k) {
                let (t_lo, t_hi) = (self.t_c[k - self.nr], self.t_c[k]);
                let want = target(k);
                let frac = if (t_lo - t_hi).abs() > f64::MIN_POSITIVE {
                    ((t_lo - want) / (t_lo - t_hi)).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let z_lo = (i as f64 - 0.5) * self.dz_m;
                return z_lo + frac * self.dz_m;
            }
        }
        self.depth_m
    }

    /// Radial extent of an isotherm at depth row `i`, in metres, walking from
    /// the axis outward and interpolating between cell centres.
    fn radial_extent_m(&self, i: usize, target: impl Fn(usize) -> f64) -> f64 {
        let base = i * self.nr;
        if self.t_c[base] < target(base) {
            return 0.0;
        }
        for j in 1..self.nr {
            let k = base + j;
            if self.t_c[k] < target(k) {
                let (t_lo, t_hi) = (self.t_c[k - 1], self.t_c[k]);
                let want = target(k);
                let frac = if (t_lo - t_hi).abs() > f64::MIN_POSITIVE {
                    ((t_lo - want) / (t_lo - t_hi)).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let r_lo = (j as f64 - 0.5) * self.dr_m;
                return r_lo + frac * self.dr_m;
            }
        }
        self.radius_m
    }

    /// Radius of the **melt pool** in metres: the widest melting-point
    /// isotherm of the disc, i.e. the largest radial extent of liquid material
    /// over all depths. Half of [`crate::station2d::StationModel2D::melt_pool_width_um`].
    pub fn melt_pool_radius_m(&self) -> f64 {
        let mut best = 0.0f64;
        for i in 0..self.nz {
            best = best.max(self.radial_extent_m(i, |k| self.melting_c[k]));
        }
        best
    }

    /// Radius of the **keyhole** in metres: the widest boiling-point isotherm
    /// of the disc — the mouth of the cavity the OCT beam looks down. A
    /// different quantity from the melt-pool radius, and never reported as it.
    pub fn keyhole_radius_m(&self) -> f64 {
        let mut best = 0.0f64;
        for i in 0..self.nz {
            best = best.max(self.radial_extent_m(i, |k| self.boiling_c[k]));
        }
        best
    }

    /// Whether the melt pool has reached the modelled rim: the one condition
    /// under which the field's width is a mesh artefact rather than a result.
    pub fn pool_at_rim(&self) -> bool {
        self.melt_pool_radius_m() >= self.radius_m * (1.0 - 1e-9)
    }

    /// Carry the thermal state of `other` over to this field, **by absolute
    /// depth from the surface and by absolute radius from the axis**: every
    /// cell takes the temperature and the liquid fraction `other` had at its
    /// own centre, bilinearly.
    ///
    /// What a joint that changes thickness mid-seam needs: the field is rebuilt
    /// over the new layer stack and a melt pool the laser has just paid for must
    /// not be thrown away. The surface and the axis are the reference planes.
    /// **A labelled model choice**: it conserves neither enthalpy nor latent
    /// heat exactly — a resampled mushy cell keeps its liquid fraction, not its
    /// energy — and it says so rather than pretending a thickness step is
    /// adiabatic.
    pub fn carry_state_from(&mut self, other: &Field2D) {
        for i in 0..self.nz {
            let z = (i as f64 + 0.5) * self.dz_m;
            for j in 0..self.nr {
                let r = (j as f64 + 0.5) * self.dr_m;
                let k = i * self.nr + j;
                self.t_c[k] = other.temperature_at_zr(z, r);
                self.liquid[k] = other.liquid_fraction_at_zr(z, r);
            }
        }
        // No cell ends up above its own boiling point: that clamp belongs to the
        // model, not to one solve.
        for k in 0..self.nz * self.nr {
            if self.t_c[k] > self.boiling_c[k] {
                self.t_c[k] = self.boiling_c[k];
            }
        }
    }

    /// Whether every cell temperature and liquid fraction is a finite number —
    /// the invariant the whole model is tested against.
    pub fn is_finite(&self) -> bool {
        self.t_c.iter().all(|t| t.is_finite()) && self.liquid.iter().all(|f| f.is_finite())
    }

    /// The largest time step an *explicit* scheme would survive on this grid:
    /// `1 / (2 alpha (1/dr² + 1/dz²))` for the most diffusive cell, in seconds.
    ///
    /// A measurement, not a limit: the ADI update takes a step of any size. It
    /// exists so a test can show the implicit field surviving ten times the
    /// explicit ceiling.
    pub fn max_explicit_dt_s(&self) -> f64 {
        let mut alpha_max = 0.0f64;
        for k in 0..self.nz * self.nr {
            let rho_cp = self.rho[k] * self.cp0[k];
            if rho_cp > 0.0 {
                alpha_max = alpha_max.max(self.k0[k] / rho_cp);
            }
        }
        if alpha_max <= 0.0 {
            return f64::INFINITY;
        }
        1.0 / (2.0 * alpha_max * (1.0 / (self.dr_m * self.dr_m) + 1.0 / (self.dz_m * self.dz_m)))
    }

    /// Advance the field by `dt_s` with one Peaceman-Rachford ADI step.
    ///
    /// `source_w_m3` is the deposited laser power per unit volume of each cell
    /// (`cells_z * cells_r` entries, row-major), `refresh_rate_1_s` the lateral
    /// refresh rate `v/L_adv` of the scan, `marangoni_gradient_n_mk` the
    /// ledger's `|dgamma/dT|` (0 switches the radial melt-spread term off, so a
    /// test can show what the term buys). Returns what the step did, including
    /// the energy the boiling clamp took out.
    ///
    /// Panics on a non-finite or non-positive step, a wrong-length source
    /// vector, or a negative refresh rate or gradient.
    pub fn step_implicit(
        &mut self,
        dt_s: f64,
        source_w_m3: &[f64],
        refresh_rate_1_s: f64,
        marangoni_gradient_n_mk: f64,
    ) -> StepDiagnostics2D {
        assert!(
            dt_s.is_finite() && dt_s > 0.0,
            "the time step must be positive, got {dt_s}"
        );
        assert!(
            refresh_rate_1_s.is_finite() && refresh_rate_1_s >= 0.0,
            "the refresh rate must be non-negative, got {refresh_rate_1_s}"
        );
        assert!(
            marangoni_gradient_n_mk.is_finite() && marangoni_gradient_n_mk >= 0.0,
            "the Marangoni gradient must be non-negative, got {marangoni_gradient_n_mk}"
        );
        let cells = self.nz * self.nr;
        assert_eq!(
            source_w_m3.len(),
            cells,
            "the source needs one entry per cell ({cells}), got {}",
            source_w_m3.len()
        );
        let enhancement = self.freeze_properties(marangoni_gradient_n_mk);
        // Peaceman-Rachford: two half-steps of dt/2, the first implicit in r
        // and explicit in z, the second the other way round.
        let h = dt_s / 2.0;
        self.sweep_radial(h, source_w_m3, refresh_rate_1_s);
        self.sweep_axial(h, source_w_m3, refresh_rate_1_s);
        self.t_c.copy_from_slice(&self.t_next);
        // Phase change: split each cell's enthalpy back into a temperature and
        // a liquid fraction, so the latent heat is paid for where it is owed.
        let mut peak = f64::MIN;
        let mut melted = 0usize;
        for k in 0..cells {
            let h_cell = self.cp_frozen[k] * (self.t_c[k] - self.ambient_c)
                + self.latent_j_kg[k] * self.liquid[k];
            let (t, f) = enthalpy_state(
                h_cell,
                self.cp_frozen[k],
                self.latent_j_kg[k],
                self.melting_c[k],
                self.ambient_c,
            );
            self.t_c[k] = t;
            self.liquid[k] = f;
            peak = peak.max(t);
            if f >= 1.0 {
                melted += 1;
            }
        }
        // The vapour cavity: no cell may sit above its boiling point. The
        // energy that would have heated it further is the vaporisation loss.
        let mut vapour = 0.0;
        for i in 0..self.nz {
            for j in 0..self.nr {
                let k = i * self.nr + j;
                if self.t_c[k] > self.boiling_c[k] {
                    let volume = self.area_m2[j] * self.dz_m;
                    vapour += self.rho[k]
                        * self.cp_frozen[k]
                        * (self.t_c[k] - self.boiling_c[k])
                        * volume;
                    self.t_c[k] = self.boiling_c[k];
                }
            }
        }
        StepDiagnostics2D {
            vapour_energy_j: vapour,
            melted_cells: melted,
            unclamped_peak_c: peak,
            marangoni_enhancement: enhancement,
            melt_pool_radius_m: self.melt_pool_radius_m(),
            keyhole_radius_m: self.keyhole_radius_m(),
        }
    }

    /// Freeze `k(T)`, `cp(T)` and the face conductances the step is linear in,
    /// evaluated at the temperature each cell has now, and build the Marangoni
    /// enhancement of the radial faces. Returns the largest enhancement applied.
    fn freeze_properties(&mut self, marangoni_gradient_n_mk: f64) -> f64 {
        let (nz, nr, dr) = (self.nz, self.nr, self.dr_m);
        let pool_r = self.melt_pool_radius_m();
        let mut applied = 1.0f64;
        for i in 0..nz {
            for j in 0..nr {
                let k = i * nr + j;
                let t = self.t_c[k];
                let kf = self.k0[k]
                    * (1.0 + self.k_coeff[k] * (t - COEFFICIENT_REFERENCE_C)).max(K_FACTOR_FLOOR);
                let cpf = self.cp0[k]
                    * (1.0 + self.cp_coeff[k] * (t - COEFFICIENT_REFERENCE_C)).max(CP_FACTOR_FLOOR);
                self.k_frozen[k] = kf;
                self.cp_frozen[k] = cpf;
                self.rho_cp[k] = self.rho[k] * cpf;
                // The Marangoni-like radial melt spread: a stress scale from the
                // solved radial gradient, an inertial velocity scale, and a
                // Peclet-like enhancement of the *radial* conductivity only.
                let mut ma = 0.0;
                if marangoni_gradient_n_mk > 0.0 && pool_r > 0.0 {
                    let jm = j.saturating_sub(1);
                    let jp = (j + 1).min(nr - 1);
                    let span = (jp - jm) as f64 * dr;
                    let grad = if span > 0.0 {
                        ((self.t_c[i * nr + jp] - self.t_c[i * nr + jm]) / span).abs()
                    } else {
                        0.0
                    };
                    let stress = marangoni_gradient_n_mk * grad;
                    let alpha = kf / self.rho_cp[k];
                    if stress > 0.0 && alpha > 0.0 {
                        let u = (stress / self.rho[k]).sqrt();
                        ma = (u * pool_r / alpha).min(MARANGONI_ENHANCEMENT_MAX);
                    }
                }
                self.enhancement[k] = ma * self.liquid[k];
                applied = applied.max(1.0 + self.enhancement[k]);
            }
        }
        // Face conductances per unit volume. Axial faces are `k_face / dz²`;
        // radial faces carry the cylindrical factor `r_{j+1/2} / (r_j dr²)`,
        // which is what makes the operator axisymmetric instead of planar.
        let dz2 = self.dz_m * self.dz_m;
        for i in 0..nz {
            for j in 0..nr {
                let k = i * nr + j;
                self.kz[k] = if i + 1 < nz {
                    harmonic(self.k_frozen[k], self.k_frozen[k + nr]) / dz2
                } else {
                    0.0
                };
                let r_out = (j as f64 + 1.0) * dr;
                let r_j = (j as f64 + 0.5) * dr;
                if j + 1 < nr {
                    let k_face = harmonic(self.k_frozen[k], self.k_frozen[k + 1]);
                    let enh = 1.0 + 0.5 * (self.enhancement[k] + self.enhancement[k + 1]);
                    self.kr[k] = k_face * enh * r_out / (r_j * dr * dr);
                } else {
                    // The rim is held at ambient: the modelled disc is a local
                    // patch of a much larger part, and the workpiece a few
                    // hundred micrometres out is neither melting nor boiling.
                    // It is deliberately *not* enhanced — the solid outside the
                    // pool has no melt flow to spread with.
                    self.kr[k] = self.k_frozen[k] * r_out / (r_j * dr * dr);
                }
            }
        }
        applied
    }

    /// Half-step 1: implicit along `r` for every depth row, explicit along `z`.
    fn sweep_radial(&mut self, h_s: f64, source: &[f64], refresh: f64) {
        let (nz, nr) = (self.nz, self.nr);
        let ambient = self.ambient_c;
        for i in 0..nz {
            let base = i * nr;
            for j in 0..nr {
                let k = base + j;
                let rc = self.rho_cp[k];
                let kr_in = if j > 0 { self.kr[k - 1] } else { 0.0 };
                let kr_out = self.kr[k];
                // The axial term is explicit in this half-step: it reads the
                // temperatures the step started from.
                let mut axial = 0.0;
                if i > 0 {
                    axial += self.kz[k - nr] * (self.t_c[k - nr] - self.t_c[k]);
                }
                if i + 1 < nz {
                    axial += self.kz[k] * (self.t_c[k + nr] - self.t_c[k]);
                }
                // A Dirichlet rim adds its conductance to the diagonal and to
                // the right-hand side; the refresh sink and the source are
                // split half per half-step, which keeps the pair second order.
                let rim = if j + 1 == nr { kr_out } else { 0.0 };
                self.sub[j] = -kr_in;
                self.sup[j] = -kr_out;
                self.diag[j] = rc / h_s + kr_out + kr_in + rim + 0.5 * refresh * rc;
                self.rhs[j] = rc / h_s * self.t_c[k]
                    + axial
                    + 0.5 * source[k]
                    + 0.5 * refresh * rc * ambient
                    + rim * ambient;
            }
            solve_tridiagonal(
                &self.sub[..nr],
                &self.diag[..nr],
                &self.sup[..nr],
                &mut self.rhs[..nr],
            );
            self.t_half[base..base + nr].copy_from_slice(&self.rhs[..nr]);
        }
    }

    /// Half-step 2: implicit along `z` for every radius column, explicit along
    /// `r`, starting from the half-step's temperatures.
    fn sweep_axial(&mut self, h_s: f64, source: &[f64], refresh: f64) {
        let (nz, nr) = (self.nz, self.nr);
        let ambient = self.ambient_c;
        for j in 0..nr {
            for i in 0..nz {
                let k = i * nr + j;
                let rc = self.rho_cp[k];
                let kz_in = if i > 0 { self.kz[k - nr] } else { 0.0 };
                let kz_out = self.kz[k];
                // The radial term is explicit here, and it reads the half-step.
                let mut radial = 0.0;
                if j > 0 {
                    radial += self.kr[k - 1] * (self.t_half[k - 1] - self.t_half[k]);
                }
                if j + 1 < nr {
                    radial += self.kr[k] * (self.t_half[k + 1] - self.t_half[k]);
                } else {
                    radial += self.kr[k] * (ambient - self.t_half[k]);
                }
                self.sub[i] = -kz_in;
                self.sup[i] = -kz_out;
                self.diag[i] = rc / h_s + kz_out + kz_in + 0.5 * refresh * rc;
                self.rhs[i] = rc / h_s * self.t_half[k]
                    + radial
                    + 0.5 * source[k]
                    + 0.5 * refresh * rc * ambient;
            }
            solve_tridiagonal(
                &self.sub[..nz],
                &self.diag[..nz],
                &self.sup[..nz],
                &mut self.rhs[..nz],
            );
            for i in 0..nz {
                self.t_next[i * nr + j] = self.rhs[i];
            }
        }
    }
}

/// Bilinear sample of a row-major `(nz x nr)` cell-centred field at `(z, r)`,
/// clamped to the field's faces.
fn bilinear(
    values: &[f64],
    nz: usize,
    nr: usize,
    dz: f64,
    dr: f64,
    z_m: f64,
    r_m: f64,
    default: f64,
) -> f64 {
    if nz == 0 || nr == 0 {
        return default;
    }
    let pos_r = (r_m / dr - 0.5).clamp(0.0, (nr - 1) as f64);
    let pos_z = (z_m / dz - 0.5).clamp(0.0, (nz - 1) as f64);
    let (j0, j1) = (
        pos_r.floor() as usize,
        ((pos_r.floor() as usize) + 1).min(nr - 1),
    );
    let (i0, i1) = (
        pos_z.floor() as usize,
        ((pos_z.floor() as usize) + 1).min(nz - 1),
    );
    let (fr, fz) = (pos_r - j0 as f64, pos_z - i0 as f64);
    let at = |i: usize, j: usize| values[i * nr + j];
    let row0 = at(i0, j0) * (1.0 - fr) + at(i0, j1) * fr;
    let row1 = at(i1, j0) * (1.0 - fr) + at(i1, j1) * fr;
    row0 * (1.0 - fz) + row1 * fz
}

/// Harmonic mean of two conductivities, i.e. two resistances in series.
fn harmonic(a: f64, b: f64) -> f64 {
    if a + b > 0.0 {
        2.0 * a * b / (a + b)
    } else {
        0.0
    }
}

/// The deposited laser power per unit volume of each cell, in W/m³: a
/// **Gaussian** beam in radius times an exponential absorption profile in
/// depth, both renormalised on the grid they are asked for.
///
/// ```text
/// q_ij = power_w * eta_ij * g_z(z_i) * g_r(r_j) / (area_j * dz)
/// g_z(z) = exp(-z / scale_m)        renormalised over the depth cells
/// g_r(r) = exp(-2 r^2 / w^2) * area_j   renormalised over the radial cells
/// ```
///
/// `g_z` is the absorption profile along the keyhole — the model deposits the
/// beam's power over the depth it has already opened, with a decay length
/// `scale_m` — and `g_r` is the beam's own Gaussian intensity profile weighted
/// by the annulus each radial cell occupies, so the power the profile hands to
/// the grid is exactly the absorbed power and no more. The per-cell
/// absorptivity `eta_ij` scales what a cell keeps, so the copper partner
/// couples worse than the aluminium one because its ledger entry says so.
///
/// Panics on a non-finite or negative power, a non-positive radius, scale or
/// cell size, a zero cell count, or a wrong-length absorptivity vector.
#[allow(clippy::too_many_arguments)]
pub fn deposition_w_m3_2d(
    power_w: f64,
    deposition_radius_m: f64,
    depth_scale_m: f64,
    dz_m: f64,
    dr_m: f64,
    cells_z: usize,
    cells_r: usize,
    absorptivity: &[f64],
) -> Vec<f64> {
    assert!(
        power_w.is_finite() && power_w >= 0.0,
        "power must be finite and >= 0, got {power_w}"
    );
    assert!(
        deposition_radius_m.is_finite() && deposition_radius_m > 0.0,
        "the deposition radius must be positive, got {deposition_radius_m}"
    );
    assert!(
        depth_scale_m.is_finite() && depth_scale_m > 0.0,
        "the depth scale must be positive, got {depth_scale_m}"
    );
    assert!(
        dz_m.is_finite() && dz_m > 0.0,
        "dz must be positive, got {dz_m}"
    );
    assert!(
        dr_m.is_finite() && dr_m > 0.0,
        "dr must be positive, got {dr_m}"
    );
    assert!(cells_z > 0 && cells_r > 0, "the grid must not be empty");
    assert_eq!(
        absorptivity.len(),
        cells_z * cells_r,
        "one absorptivity per cell ({}), got {}",
        cells_z * cells_r,
        absorptivity.len()
    );
    let mut g_z = vec![0.0f64; cells_z];
    let mut sum_z = 0.0;
    for (i, g) in g_z.iter_mut().enumerate() {
        *g = (-(i as f64 + 0.5) * dz_m / depth_scale_m).exp();
        sum_z += *g;
    }
    assert!(
        sum_z > 0.0,
        "the depth profile must not vanish over the grid"
    );
    let mut g_r = vec![0.0f64; cells_r];
    let mut area = vec![0.0f64; cells_r];
    let mut sum_r = 0.0;
    for j in 0..cells_r {
        let r = (j as f64 + 0.5) * dr_m;
        area[j] = 2.0 * std::f64::consts::PI * r * dr_m;
        g_r[j] = (-2.0 * r * r / (deposition_radius_m * deposition_radius_m)).exp() * area[j];
        sum_r += g_r[j];
    }
    assert!(
        sum_r > 0.0,
        "the Gaussian deposition profile must not vanish over the grid"
    );
    let mut out = vec![0.0f64; cells_z * cells_r];
    for i in 0..cells_z {
        for j in 0..cells_r {
            let k = i * cells_r + j;
            out[k] =
                power_w * absorptivity[k] * (g_z[i] / sum_z) * (g_r[j] / sum_r) / (area[j] * dz_m);
        }
    }
    out
}
