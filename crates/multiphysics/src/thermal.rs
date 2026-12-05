//! The 1-D depth-resolved thermal field, its phase change and its melt front.
//!
//! **Reduced order, and deliberately so.** The field is one column of the
//! workpiece, resolved in depth only: `n` cells over the joint's thickness,
//! cell-centred temperatures in °C, and the two partners' constants from
//! [`crate::Material`]. What it solves is the heat equation with a phase change
//! and one extra term that stands in for the scan:
//!
//! ```text
//! rho cp dT/dt = d/dz( k dT/dz ) + q(z) - rho cp (v/L_adv) (T - T_amb)
//!                                                     ^^^^^^^^^^^^^^^^^^^^^^
//!                        the lateral refresh of a moving source (see below)
//! ```
//!
//! * **Time stepping is backward Euler**, i.e. implicit and unconditionally
//!   stable: every step is one tridiagonal solve (a Thomas algorithm written
//!   here, no dependency). There is no CFL condition to respect, which is why
//!   [`ThermalField::max_explicit_dt_s`] exists only as a *measurement* — a
//!   test drives the implicit update at ten times that limit and the field
//!   stays finite and monotone.
//! * **The phase change is an enthalpy projection, so the latent heat is paid
//!   for exactly.** Each cell carries a liquid fraction as state. After the
//!   solve, a cell's enthalpy `h = cp (T - T_amb) + L f` is split back into a
//!   temperature and a fraction over the solidification interval
//!   `Tm +- [`crate::material::MUSHY_HALF_WIDTH_C`]`, which is where the latent
//!   heat of fusion is absorbed. Unlike an apparent heat capacity this does not
//!   depend on the step being small enough to land inside the interval: a cell
//!   that a large step pushes past `Tm` spends its excess on melting before it
//!   is allowed to heat further, and a cell that cools below `Tm` gives its
//!   latent heat back before it may cool further. Energy is conserved cell by
//!   cell, in both directions.
//! * **Above the boiling point the material is a vapour cavity, not a hotter
//!   solid.** The solved temperature is clamped at `Tb` and the energy the
//!   clamp removed is returned as `vapour_energy_j_m2`: that is the model's
//!   keyhole — the depth at which the field reaches `Tb` — and the discarded
//!   energy is the recoil/vaporisation loss the model does not resolve.
//! * **The lateral refresh is the reduction that keeps this 1-D.** A real
//!   moving source advects heat sideways out of the column it is heating; in a
//!   depth-only model that appears as a relaxation toward ambient with rate
//!   `v / L_adv`, where `L_adv` is the beam's extent along the scan. It is why
//!   a faster scan heats a thinner layer (a smaller `v` means a longer dwell),
//!   and it is a labelled model choice, not a term any cited paper states.
//!
//! Two faces, two boundary conditions: the top face is adiabatic (the laser is
//! the volumetric source `q`, not a surface flux) and the back face is adiabatic
//! too (the model resolves neither the backing nor the clamp). Conduction
//! between cells of different partners uses the harmonic mean of the two
//! conductivities, i.e. two resistances in series.
//!
//! **Model-level only:** no convection, no Marangoni flow, no recoil pressure,
//! no temperature-dependent properties, no measured material data, and no
//! predicted weld penetration anywhere in it.

use crate::material::{Material, MUSHY_HALF_WIDTH_C};

/// One sheet of the joint: a material and how thick it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The sheet's constants.
    pub material: Material,
    /// Its thickness in metres.
    pub thickness_m: f64,
}

impl Layer {
    /// A layer of `thickness_m` metres of `material`.
    pub fn new(material: Material, thickness_m: f64) -> Layer {
        Layer {
            material,
            thickness_m,
        }
    }
}

/// What one implicit step reports back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepDiagnostics {
    /// Energy per unit area the boiling clamp removed, in J/m²: the
    /// vaporisation loss the model counts but does not resolve.
    pub vapour_energy_j_m2: f64,
    /// How many cells are fully liquid after the step.
    pub melted_cells: usize,
    /// Largest cell temperature before the boiling clamp, in °C.
    pub unclamped_peak_c: f64,
}

/// The 1-D thermal field.
#[derive(Clone, Debug, PartialEq)]
pub struct ThermalField {
    n: usize,
    dz_m: f64,
    depth_m: f64,
    ambient_c: f64,
    /// Cell-centred temperature in °C, index 0 at the surface.
    t_c: Vec<f64>,
    /// Liquid fraction per cell, 0..1.
    liquid: Vec<f64>,
    /// Per-cell properties (constant in time, so the step allocates nothing).
    rho: Vec<f64>,
    cp: Vec<f64>,
    k: Vec<f64>,
    melting_c: Vec<f64>,
    boiling_c: Vec<f64>,
    latent_j_kg: Vec<f64>,
    absorptivity: Vec<f64>,
    /// Conductivity of the `n + 1` faces, both outer ones zero (adiabatic).
    face_k: Vec<f64>,
    // Tridiagonal scratch: sub-diagonal, diagonal, super-diagonal, right-hand side.
    sub: Vec<f64>,
    diag: Vec<f64>,
    sup: Vec<f64>,
    rhs: Vec<f64>,
    t_next: Vec<f64>,
}

impl ThermalField {
    /// Build a field of `cells` cells over the layers' total thickness,
    /// everywhere at `ambient_c`.
    ///
    /// Panics when a layer is not thicker than zero, when the layer count is
    /// empty, or when `cells` is smaller than [`ThermalField::MIN_CELLS`]: a
    /// field that cannot resolve its own phase change is not built.
    pub fn new(layers: &[Layer], cells: usize, ambient_c: f64) -> ThermalField {
        assert!(!layers.is_empty(), "the field needs at least one layer");
        assert!(
            cells >= Self::MIN_CELLS,
            "the field needs at least {} cells",
            Self::MIN_CELLS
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
        let dz_m = depth_m / cells as f64;
        let mut f = ThermalField {
            n: cells,
            dz_m,
            depth_m,
            ambient_c,
            t_c: vec![ambient_c; cells],
            liquid: vec![0.0; cells],
            rho: vec![0.0; cells],
            cp: vec![0.0; cells],
            k: vec![0.0; cells],
            melting_c: vec![0.0; cells],
            boiling_c: vec![0.0; cells],
            latent_j_kg: vec![0.0; cells],
            absorptivity: vec![0.0; cells],
            face_k: vec![0.0; cells + 1],
            sub: vec![0.0; cells],
            diag: vec![1.0; cells],
            sup: vec![0.0; cells],
            rhs: vec![0.0; cells],
            t_next: vec![ambient_c; cells],
        };
        // Cumulative depth of every layer boundary, so a cell centre can find
        // its layer by a walk instead of by a floating-point comparison against
        // a thickness that may not divide the grid.
        let mut bounds = Vec::with_capacity(layers.len() + 1);
        let mut acc = 0.0;
        bounds.push(0.0f64);
        for l in layers {
            acc += l.thickness_m;
            bounds.push(acc);
        }
        for i in 0..cells {
            let centre = (i as f64 + 0.5) * dz_m;
            let mut li = layers.len() - 1;
            for (b, edge) in bounds.iter().enumerate().skip(1) {
                if centre < *edge {
                    li = b - 1;
                    break;
                }
            }
            let m = &layers[li].material;
            f.rho[i] = m.rho_kg_m3;
            f.cp[i] = m.cp_j_kgk;
            f.k[i] = m.k_w_mk;
            f.melting_c[i] = m.melting_c;
            f.boiling_c[i] = m.boiling_c;
            f.latent_j_kg[i] = m.latent_j_kg;
            f.absorptivity[i] = m.absorptivity;
        }
        // Harmonic mean on the interior faces, zero on the two outer ones.
        for i in 1..cells {
            let (ka, kb) = (f.k[i - 1], f.k[i]);
            f.face_k[i] = if ka + kb > 0.0 {
                2.0 * ka * kb / (ka + kb)
            } else {
                0.0
            };
        }
        f
    }

    /// Smallest cell count the field accepts.
    pub const MIN_CELLS: usize = 8;

    /// Number of cells.
    pub fn cells(&self) -> usize {
        self.n
    }

    /// Cell thickness in metres.
    pub fn cell_m(&self) -> f64 {
        self.dz_m
    }

    /// Depth the field covers, in metres: the joint's total thickness.
    pub fn depth_m(&self) -> f64 {
        self.depth_m
    }

    /// Ambient temperature the field started from, in °C.
    pub fn ambient_c(&self) -> f64 {
        self.ambient_c
    }

    /// Temperature of cell `i` in °C, or `None` out of range.
    pub fn cell_temperature_c(&self, i: usize) -> Option<f64> {
        self.t_c.get(i).copied()
    }

    /// Liquid fraction of cell `i` in 0..1, or `None` out of range.
    pub fn liquid_fraction(&self, i: usize) -> Option<f64> {
        self.liquid.get(i).copied()
    }

    /// Absorptivity of cell `i`, or `None` out of range.
    pub fn cell_absorptivity(&self, i: usize) -> Option<f64> {
        self.absorptivity.get(i).copied()
    }

    /// Every cell's absorptivity, in depth order: the per-cell weights the
    /// deposition applies to the incident power.
    pub fn absorptivities(&self) -> &[f64] {
        &self.absorptivity
    }

    /// Peak temperature of the field, in °C.
    pub fn max_temperature_c(&self) -> f64 {
        self.t_c.iter().cloned().fold(f64::MIN, f64::max)
    }

    /// Temperature at depth `z` in metres, interpolated between cell centres
    /// and clamped to the field's faces.
    pub fn temperature_at_m(&self, z_m: f64) -> f64 {
        if self.n == 0 {
            return self.ambient_c;
        }
        let z = z_m.clamp(0.0, self.depth_m);
        let pos = z / self.dz_m - 0.5;
        if pos <= 0.0 {
            return self.t_c[0];
        }
        let i = pos.floor() as usize;
        if i + 1 >= self.n {
            return self.t_c[self.n - 1];
        }
        let frac = pos - i as f64;
        self.t_c[i] * (1.0 - frac) + self.t_c[i + 1] * frac
    }

    /// The field sampled at `samples` evenly spaced depths from the surface to
    /// the back face, in °C — the depth-resolved temperature API.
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

    /// Liquid fraction at depth `z` in metres, interpolated between cell
    /// centres and clamped to the field's faces — the companion of
    /// [`ThermalField::temperature_at_m`], so a thermal state can be carried
    /// from one depth grid to another without losing the phase it is in.
    pub fn liquid_fraction_at_m(&self, z_m: f64) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        let z = z_m.clamp(0.0, self.depth_m);
        let pos = z / self.dz_m - 0.5;
        if pos <= 0.0 {
            return self.liquid[0];
        }
        let i = pos.floor() as usize;
        if i + 1 >= self.n {
            return self.liquid[self.n - 1];
        }
        let frac = pos - i as f64;
        self.liquid[i] * (1.0 - frac) + self.liquid[i + 1] * frac
    }

    /// Carry the thermal state of `other` over to this field, **by absolute
    /// depth from the surface**: every cell takes the temperature and the liquid
    /// fraction `other` had at that cell's centre.
    ///
    /// This is what a joint that changes thickness mid-seam needs (a thickness
    /// step, a gap): the field must be rebuilt over the new layer stack, and
    /// rebuilding it cold would throw away a melt pool the laser has just paid
    /// for. The surface is the reference plane — the top sheet has not moved — so the
    /// molten material stays where it was and the material that is no longer in
    /// the joint simply leaves the model. A cell deeper than `other` went (a
    /// *thicker* joint) inherits `other`'s back-face state, which is the only
    /// honest guess available: nothing below the old back face was ever solved
    /// for.
    ///
    /// No cell ends up above its own boiling point, because that clamp belongs
    /// to the model and not to one solve. **A labelled model choice**: it
    /// conserves neither enthalpy nor latent heat exactly — a resampled mushy
    /// cell keeps its liquid fraction, not its energy — and it says so rather
    /// than pretending a thickness step is adiabatic.
    pub fn carry_state_from(&mut self, other: &ThermalField) {
        for i in 0..self.n {
            let z = (i as f64 + 0.5) * self.dz_m;
            self.t_c[i] = other.temperature_at_m(z);
            self.liquid[i] = other.liquid_fraction_at_m(z);
        }
        for i in 0..self.n {
            if self.t_c[i] > self.boiling_c[i] {
                self.t_c[i] = self.boiling_c[i];
            }
        }
    }

    /// Whether every cell temperature and liquid fraction is a finite number —
    /// the invariant the whole model is tested against.
    pub fn is_finite(&self) -> bool {
        self.t_c.iter().all(|t| t.is_finite()) && self.liquid.iter().all(|f| f.is_finite())
    }

    /// The largest time step an *explicit* scheme would survive on this grid:
    /// `dz² / (2 alpha)` for the most diffusive cell, in seconds.
    ///
    /// A measurement, not a limit: the update below is implicit and takes a
    /// step of any size. It exists so a test can show the implicit field
    /// surviving ten times the explicit ceiling.
    pub fn max_explicit_dt_s(&self) -> f64 {
        let mut alpha_max = 0.0f64;
        for i in 0..self.n {
            let rho_cp = self.rho[i] * self.cp[i];
            if rho_cp > 0.0 {
                alpha_max = alpha_max.max(self.k[i] / rho_cp);
            }
        }
        if alpha_max <= 0.0 {
            return f64::INFINITY;
        }
        self.dz_m * self.dz_m / (2.0 * alpha_max)
    }

    /// Advance the field by `dt_s` with backward Euler.
    ///
    /// `source_w_m3` is the deposited laser power per unit volume of each cell
    /// (length `cells`), `refresh_rate_1_s` the lateral refresh rate `v/L_adv`
    /// of the scan. Returns what the step did, including the energy the
    /// boiling clamp took out. Panics on a non-finite or non-positive step, a
    /// wrong-length source vector, or a negative refresh rate.
    pub fn step_implicit(
        &mut self,
        dt_s: f64,
        source_w_m3: &[f64],
        refresh_rate_1_s: f64,
    ) -> StepDiagnostics {
        assert!(
            dt_s.is_finite() && dt_s > 0.0,
            "the time step must be positive, got {dt_s}"
        );
        assert!(
            refresh_rate_1_s.is_finite() && refresh_rate_1_s >= 0.0,
            "the refresh rate must be non-negative, got {refresh_rate_1_s}"
        );
        assert_eq!(
            source_w_m3.len(),
            self.n,
            "the source needs one entry per cell ({}), got {}",
            self.n,
            source_w_m3.len()
        );
        // One backward-Euler solve on the sensible heat, then the phase change.
        self.build_system(dt_s, source_w_m3, refresh_rate_1_s);
        self.t_next.copy_from_slice(&self.rhs);
        solve_tridiagonal(&self.sub, &self.diag, &self.sup, &mut self.t_next);
        self.t_c.copy_from_slice(&self.t_next);
        // Phase change: split each cell's enthalpy back into a temperature and
        // a liquid fraction, so the latent heat is paid for where it is owed.
        let mut peak = f64::MIN;
        let mut melted = 0usize;
        for i in 0..self.n {
            let (t, f) = enthalpy_state(
                self.enthalpy_j_kg(i),
                self.cp[i],
                self.latent_j_kg[i],
                self.melting_c[i],
                self.ambient_c,
            );
            self.t_c[i] = t;
            self.liquid[i] = f;
            peak = peak.max(t);
            if f >= 1.0 {
                melted += 1;
            }
        }
        // The vapour cavity: no cell may sit above its boiling point. The
        // energy that would have heated it further is the vaporisation loss.
        let mut vapour = 0.0;
        for i in 0..self.n {
            if self.t_c[i] > self.boiling_c[i] {
                vapour += self.rho[i] * self.cp[i] * (self.t_c[i] - self.boiling_c[i]) * self.dz_m;
                self.t_c[i] = self.boiling_c[i];
            }
        }
        StepDiagnostics {
            vapour_energy_j_m2: vapour,
            unclamped_peak_c: peak,
            melted_cells: melted,
        }
    }

    /// The enthalpy a cell holds per unit mass, in J/kg: its sensible heat
    /// above ambient plus the latent heat of the fraction already melted.
    fn enthalpy_j_kg(&self, i: usize) -> f64 {
        self.cp[i] * (self.t_c[i] - self.ambient_c) + self.latent_j_kg[i] * self.liquid[i]
    }

    /// Assemble the backward-Euler system `A T = d` for this step.
    fn build_system(&mut self, dt_s: f64, source_w_m3: &[f64], refresh: f64) {
        let dz2 = self.dz_m * self.dz_m;
        for i in 0..self.n {
            let rho_cp = self.rho[i] * self.cp[i];
            let k_lo = self.face_k[i];
            let k_hi = self.face_k[i + 1];
            let diff_lo = dt_s * k_lo / (rho_cp * dz2);
            let diff_hi = dt_s * k_hi / (rho_cp * dz2);
            // The lateral refresh carries sensible heat only: no latent heat
            // leaves the column with the scan.
            let adv = dt_s * refresh;
            self.sub[i] = -diff_lo;
            self.sup[i] = -diff_hi;
            self.diag[i] = 1.0 + diff_lo + diff_hi + adv;
            self.rhs[i] = self.t_c[i] + dt_s * source_w_m3[i] / rho_cp + adv * self.ambient_c;
        }
        // Dirichlet-free boundaries: the outer faces are adiabatic, so the
        // first cell has no sub-diagonal and the last no super-diagonal.
        self.sub[0] = 0.0;
        self.sup[self.n - 1] = 0.0;
    }

    /// Depth at which the field first falls below `temperature_c`, in metres,
    /// walking from the surface down.
    ///
    /// `0.0` when the surface is already colder, and the field's full depth
    /// when no cell is colder — i.e. the isotherm has left the joint, which is
    /// the model's blow-through condition. Linear between cell centres, and the
    /// half cell at the surface is treated as surface temperature (below the
    /// model's resolution).
    pub fn isotherm_depth_m(&self, temperature_c: f64) -> f64 {
        if self.n == 0 || self.t_c[0] < temperature_c {
            return 0.0;
        }
        for i in 1..self.n {
            if self.t_c[i] < temperature_c {
                let (t_lo, t_hi) = (self.t_c[i - 1], self.t_c[i]);
                let frac = if (t_lo - t_hi).abs() > f64::MIN_POSITIVE {
                    (t_lo - temperature_c) / (t_lo - t_hi)
                } else {
                    0.5
                };
                let z_lo = (i as f64 - 0.5) * self.dz_m;
                return z_lo + frac * self.dz_m;
            }
        }
        self.depth_m
    }

    /// Depth of the melt front in metres: where the field reaches the *melting
    /// point of the cell it is in*, i.e. the deepest liquid material.
    ///
    /// The melting point changes with the partner, so this walks the cells and
    /// interpolates each cell against its own `Tm` rather than against one
    /// number: the front crosses the Al/Cu interface at the copper's melting
    /// point, not the aluminium's.
    pub fn melt_front_m(&self) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        let over = |i: usize| self.t_c[i] >= self.melting_c[i];
        if !over(0) {
            return 0.0;
        }
        for i in 1..self.n {
            if !over(i) {
                let (t_lo, t_hi) = (self.t_c[i - 1], self.t_c[i]);
                let target = self.melting_c[i];
                let frac = if (t_lo - t_hi).abs() > f64::MIN_POSITIVE {
                    ((t_lo - target) / (t_lo - t_hi)).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let z_lo = (i as f64 - 0.5) * self.dz_m;
                return z_lo + frac * self.dz_m;
            }
        }
        self.depth_m
    }

    /// Depth of the keyhole in metres: where the field reaches the boiling point
    /// **of the material at that depth**, i.e. the deepest material the model
    /// counts as a vapour cavity.
    ///
    /// The boiling point is the cell's own, so in a bi-material joint the cavity
    /// can stall at the interface: the aluminium boils at 2470 °C and the copper
    /// under it not until 2562 °C, and the model says so rather than inventing an
    /// alloying or vapour-pressure rule it does not have.
    ///
    /// `0.0` while nothing boils (a conduction-mode pool has no cavity), the
    /// field's full depth when every cell does — the blow-through condition.
    pub fn keyhole_front_m(&self) -> f64 {
        if self.n == 0 || self.t_c[0] < self.boiling_c[0] {
            return 0.0;
        }
        for i in 1..self.n {
            if self.t_c[i] < self.boiling_c[i] {
                let (t_lo, t_hi) = (self.t_c[i - 1], self.t_c[i]);
                let target = self.boiling_c[i];
                let frac = if (t_lo - t_hi).abs() > f64::MIN_POSITIVE {
                    ((t_lo - target) / (t_lo - t_hi)).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let z_lo = (i as f64 - 0.5) * self.dz_m;
                return z_lo + frac * self.dz_m;
            }
        }
        self.depth_m
    }
}

/// Liquid fraction of a cell at `t_c` with melting point `melting_c`: 0 below
/// the mushy interval, 1 above it, linear in between.
pub fn liquid_fraction(t_c: f64, melting_c: f64) -> f64 {
    let half = MUSHY_HALF_WIDTH_C;
    ((t_c - (melting_c - half)) / (2.0 * half)).clamp(0.0, 1.0)
}

/// Split a cell's enthalpy back into a temperature and a liquid fraction.
///
/// The inverse of `h(T, f) = cp (T - T_amb) + L f` with `f` rising linearly from
/// 0 at the solidus `Tm - dT` to 1 at the liquidus `Tm + dT`
/// (`dT = [`MUSHY_HALF_WIDTH_C`]`). Because `h` is strictly increasing in `T`
/// this is a three-branch inversion, and it is exact: whatever enthalpy a cell
/// holds, it comes back as one `(T, f)` pair that holds exactly that enthalpy,
/// so no latent heat is created, lost, or counted twice. A cell with no latent
/// heat (`latent_j_kg == 0`) is a pure sensible-heat cell.
pub fn enthalpy_state(
    enthalpy_j_kg: f64,
    cp_j_kgk: f64,
    latent_j_kg: f64,
    melting_c: f64,
    ambient_c: f64,
) -> (f64, f64) {
    let half = MUSHY_HALF_WIDTH_C;
    let solidus = melting_c - half;
    let liquidus = melting_c + half;
    let h_solid = cp_j_kgk * (solidus - ambient_c);
    let h_liquid = cp_j_kgk * (liquidus - ambient_c) + latent_j_kg;
    if enthalpy_j_kg <= h_solid || latent_j_kg <= 0.0 {
        // Fully solid: all of it is sensible heat.
        return (ambient_c + enthalpy_j_kg / cp_j_kgk, 0.0);
    }
    if enthalpy_j_kg >= h_liquid {
        // Fully liquid: the latent heat is paid, the rest is sensible.
        return (ambient_c + (enthalpy_j_kg - latent_j_kg) / cp_j_kgk, 1.0);
    }
    // In the interval: `h = cp (T - T_amb) + L (T - solidus) / (2 dT)`, linear
    // in `T`, so invert it in one step.
    let slope = cp_j_kgk + latent_j_kg / (2.0 * half);
    let t = (enthalpy_j_kg + cp_j_kgk * ambient_c + latent_j_kg * solidus / (2.0 * half)) / slope;
    let f = ((t - solidus) / (2.0 * half)).clamp(0.0, 1.0);
    (t, f)
}

/// Solve the tridiagonal system `A x = d` **in place** in `d`.
///
/// The Thomas algorithm, written out because the workspace adds no dependency
/// for it: a forward sweep that eliminates the sub-diagonal and a backward
/// substitution. No pivoting: the matrix is strictly diagonally dominant by
/// construction (`diag > |sub| + |sup|`), which is what makes the sweep both
/// stable and free of division by zero.
pub fn solve_tridiagonal(sub: &[f64], diag: &[f64], sup: &[f64], d: &mut [f64]) {
    let n = d.len();
    if n == 0 {
        return;
    }
    let mut c_prime = vec![0.0f64; n];
    let mut denom = diag[0];
    assert!(
        denom.abs() > f64::MIN_POSITIVE,
        "the tridiagonal diagonal must not vanish"
    );
    c_prime[0] = sup[0] / denom;
    d[0] = d[0] / denom;
    for i in 1..n {
        denom = diag[i] - sub[i] * c_prime[i - 1];
        assert!(
            denom.abs() > f64::MIN_POSITIVE,
            "the tridiagonal diagonal must not vanish"
        );
        c_prime[i] = if i + 1 < n { sup[i] / denom } else { 0.0 };
        d[i] = (d[i] - sub[i] * d[i - 1]) / denom;
    }
    for i in (0..n - 1).rev() {
        d[i] -= c_prime[i] * d[i + 1];
    }
}

/// The deposited laser power per unit volume of each cell, in W/m³.
///
/// ```text
/// q_i = power_w * eta_i * g(z_i) / (area_m2 * dz)      sum_i g = 1
/// g(z) = exp(-z / scale_m)  renormalised over the grid
/// ```
///
/// `g` is the absorption profile along the keyhole: the model deposits the
/// beam's power over the depth it has already opened, with a decay length
/// `scale_m` — a labelled model choice standing in for the multiple
/// reflections inside the keyhole, which no reduced-order model resolves. The
/// per-cell absorptivity `eta_i` scales what that cell keeps, so the copper
/// partner couples worse than the aluminium one simply because its ledger
/// entry says so. Panics on a non-finite or negative power, a non-positive area
/// or scale, or a non-positive cell size.
pub fn deposition_w_m3(
    power_w: f64,
    area_m2: f64,
    scale_m: f64,
    dz_m: f64,
    cells: usize,
    absorptivity: &[f64],
) -> Vec<f64> {
    assert!(
        power_w.is_finite() && power_w >= 0.0,
        "power must be finite and >= 0, got {power_w}"
    );
    assert!(
        area_m2.is_finite() && area_m2 > 0.0,
        "area must be positive, got {area_m2}"
    );
    assert!(
        scale_m.is_finite() && scale_m > 0.0,
        "scale must be positive, got {scale_m}"
    );
    assert!(
        dz_m.is_finite() && dz_m > 0.0,
        "dz must be positive, got {dz_m}"
    );
    assert_eq!(absorptivity.len(), cells, "one absorptivity per cell");
    let mut weights = vec![0.0f64; cells];
    let mut sum = 0.0;
    for (i, w) in weights.iter_mut().enumerate() {
        let z = (i as f64 + 0.5) * dz_m;
        *w = (-z / scale_m).exp();
        sum += *w;
    }
    assert!(
        sum > 0.0,
        "the absorption profile must not vanish over the grid"
    );
    let volume = area_m2 * dz_m;
    weights
        .iter()
        .zip(absorptivity.iter())
        .map(|(w, eta)| power_w * eta * w / (sum * volume))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::Sources;

    fn al() -> Material {
        Material::aluminium(Sources::load())
    }

    fn cu() -> Material {
        Material::copper(Sources::load())
    }

    fn field(cells: usize) -> ThermalField {
        ThermalField::new(
            &[Layer::new(al(), 450e-6), Layer::new(cu(), 300e-6)],
            cells,
            25.0,
        )
    }

    #[test]
    fn the_grid_covers_the_joint_and_its_two_partners() {
        let f = field(96);
        assert!((f.depth_m() - 750e-6).abs() < 1e-12);
        assert!((f.cell_m() - 750e-6 / 96.0).abs() < 1e-18);
        // 450 um of aluminium on top of 300 um of copper: the first cell centre
        // at or below the interface carries copper's constants, the one above
        // it aluminium's.
        let interface = (0..96)
            .find(|&i| (i as f64 + 0.5) * f.cell_m() >= 450e-6)
            .expect("the interface is inside the grid");
        assert!((f.absorptivity[interface - 1] - 0.10).abs() < 1e-12);
        assert!((f.absorptivity[interface] - 0.05).abs() < 1e-12);
        assert!((f.melting_c[interface] - 1085.0).abs() < 1e-9);
        assert!((f.melting_c[interface - 1] - 660.0).abs() < 1e-9);
        // Harmonic mean on the interface face, the pure value elsewhere.
        let harmonic = 2.0 * 235.0 * 385.0 / (235.0 + 385.0);
        assert!((f.face_k[interface] - harmonic).abs() < 1e-9);
        assert!((f.face_k[1] - 235.0).abs() < 1e-9);
        // Adiabatic outside.
        assert_eq!(f.face_k[0], 0.0);
        assert_eq!(f.face_k[96], 0.0);
        // Starts ambient, solid, and finite.
        assert!(f.t_c.iter().all(|t| (*t - 25.0).abs() < 1e-12));
        assert!(f.liquid.iter().all(|l| *l == 0.0));
        assert!(f.is_finite());
    }

    #[test]
    fn no_power_leaves_the_field_at_ambient() {
        let mut f = field(48);
        let source = vec![0.0; 48];
        for _ in 0..50 {
            let d = f.step_implicit(1.0e-3, &source, 500.0);
            assert_eq!(d.vapour_energy_j_m2, 0.0);
        }
        assert!(
            f.t_c.iter().all(|t| (*t - 25.0).abs() < 1e-9),
            "{:?}",
            f.t_c
        );
        assert_eq!(f.melt_front_m(), 0.0);
        assert_eq!(f.keyhole_front_m(), 0.0);
    }

    #[test]
    fn the_implicit_update_survives_ten_times_the_explicit_limit() {
        // Backward Euler has no CFL condition: this is the test that says so.
        let mut f = field(96);
        let explicit = f.max_explicit_dt_s();
        assert!(explicit.is_finite() && explicit > 0.0, "{explicit}");
        let dt = explicit * 10.0;
        let source = deposition_w_m3(800.0, 8.0e-8, 300e-6, f.cell_m(), 96, &f.absorptivity);
        let mut last_peak = f64::MIN;
        for _ in 0..20 {
            let d = f.step_implicit(dt, &source, 547.0);
            assert!(f.is_finite(), "the field left the finite range");
            let peak = f.max_temperature_c();
            assert!(peak >= 25.0 && peak <= 2470.0 + 1e-9, "peak {peak}");
            // A hotter step never cools the field while the source stays on.
            assert!(
                peak + 1e-9 >= last_peak,
                "peak fell from {last_peak} to {peak}"
            );
            last_peak = peak;
            let _ = d;
        }
    }

    #[test]
    fn the_field_is_monotone_in_depth_and_never_undershoots_ambient() {
        // A surface source with no sinking must produce a profile that falls
        // with depth and never dips below ambient (no explicit-scheme ringing).
        let mut f = field(64);
        let source = deposition_w_m3(800.0, 8.0e-8, 200e-6, f.cell_m(), 64, &f.absorptivity);
        for _ in 0..200 {
            f.step_implicit(2.0e-5, &source, 547.0);
        }
        assert!(f.is_finite());
        assert!(
            f.t_c.iter().all(|t| *t >= 25.0 - 1e-9),
            "undershoot: {:?}",
            f.t_c
        );
        for i in 1..64 {
            assert!(f.t_c[i] <= f.t_c[i - 1] + 1e-6, "not monotone at cell {i}");
        }
        // The melt front sits between the surface and the back face, and the
        // keyhole (the boiling isotherm) is *shallower* than the melt front:
        // that ordering is the whole keyhole-vs-melt-pool distinction.
        let melt = f.melt_front_m();
        let keyhole = f.keyhole_front_m();
        assert!(melt > 0.0 && melt <= f.depth_m(), "melt {melt}");
        assert!(
            keyhole <= melt + 1e-12,
            "keyhole {keyhole} deeper than melt {melt}"
        );
        // An isotherm above the whole field is not crossed at all.
        assert_eq!(f.isotherm_depth_m(f.max_temperature_c() + 1.0), 0.0);
    }

    #[test]
    fn the_latent_heat_sink_is_visible_in_the_energy_balance() {
        // Two identical fields, one with the latent heat switched off, driven
        // by the same source and losing nothing: the one that pays for the
        // phase change must end up with less sensible heat and a shallower
        // melt front. This is the term the open-source weld solvers carry.
        let hot = Material::aluminium(Sources::load());
        let mut cold = hot.clone();
        cold.latent_j_kg = 0.0;
        let dz = 750e-6 / 64.0;
        let mut with_latent = ThermalField::new(&[Layer::new(hot, 750e-6)], 64, 25.0);
        let mut without_latent = ThermalField::new(&[Layer::new(cold, 750e-6)], 64, 25.0);
        let src = deposition_w_m3(400.0, 8.0e-8, 200e-6, dz, 64, &with_latent.absorptivity);
        for _ in 0..120 {
            with_latent.step_implicit(2.0e-5, &src, 0.0);
            without_latent.step_implicit(2.0e-5, &src, 0.0);
        }
        let sensible = |f: &ThermalField| -> f64 {
            (0..64)
                .map(|i| f.rho[i] * f.cp[i] * (f.t_c[i] - 25.0) * dz)
                .sum()
        };
        assert!(
            sensible(&with_latent) < sensible(&without_latent),
            "latent heat must cost sensible heat: {} vs {}",
            sensible(&with_latent),
            sensible(&without_latent)
        );
        let (melt_with, melt_without) = (with_latent.melt_front_m(), without_latent.melt_front_m());
        assert!(
            melt_with > 0.0 && melt_without > 0.0,
            "nothing melted: {melt_with}"
        );
        assert!(
            melt_with < melt_without,
            "latent heat must cost melt depth: {melt_with} vs {melt_without}"
        );
        // And the liquid fraction is in range wherever the field melted.
        for i in 0..64 {
            let liq = with_latent.liquid[i];
            assert!((0.0..=1.0).contains(&liq), "liquid fraction {liq}");
            if with_latent.t_c[i] > 660.0 + MUSHY_HALF_WIDTH_C {
                assert_eq!(liq, 1.0);
            }
        }
    }

    #[test]
    fn the_vapour_clamp_reports_the_energy_it_took() {
        let mut f = field(48);
        // A source far beyond what the joint can absorb: the clamp is what
        // keeps the field at the boiling point, and it must say how much it
        // threw away rather than heating the foil to 10^5 K.
        let src = deposition_w_m3(50_000.0, 8.0e-8, 100e-6, f.cell_m(), 48, &f.absorptivity);
        let mut total = 0.0;
        for _ in 0..40 {
            total += f.step_implicit(2.0e-5, &src, 547.0).vapour_energy_j_m2;
        }
        assert!(total > 0.0, "the clamp removed nothing");
        assert!(
            f.max_temperature_c() <= 2470.0 + 1e-9,
            "{}",
            f.max_temperature_c()
        );
        assert!(f.is_finite());
    }

    #[test]
    fn the_isotherms_interpolate_and_saturate_at_the_back_face() {
        let mut f = field(32);
        // Everything at 1500 C: the aluminium melting point (660 C) is crossed
        // nowhere inside the field, so the melt front is the full depth —
        // the field is molten through, which is what the clamp reports.
        for t in f.t_c.iter_mut() {
            *t = 1500.0;
        }
        for i in 0..32 {
            f.liquid[i] = liquid_fraction(f.t_c[i], f.melting_c[i]);
        }
        assert!((f.melt_front_m() - f.depth_m()).abs() < 1e-12);
        // The boiling point (2470 C) is nowhere reached: no keyhole at all.
        assert_eq!(f.keyhole_front_m(), 0.0);
        // A linear profile: the isotherm must land where the line says.
        for (i, t) in f.t_c.iter_mut().enumerate() {
            *t = 2000.0 - 1000.0 * (i as f64 / 31.0);
        }
        let z = f.isotherm_depth_m(1500.0);
        assert!(z > 0.0 && z < f.depth_m(), "{z}");
        let expect = (2000.0 - 1500.0) / 1000.0 * 31.0 * f.cell_m();
        assert!((z - expect).abs() < f.cell_m() * 1.5, "{z} vs {expect}");
        // Below everything: no crossing at all.
        assert_eq!(f.isotherm_depth_m(3000.0), 0.0);
        // Above everything: the isotherm has left the joint.
        assert!((f.isotherm_depth_m(0.0) - f.depth_m()).abs() < 1e-12);
        // The temperature API interpolates the same line.
        assert!((f.temperature_at_m(0.0) - 2000.0).abs() < 1e-9);
        assert!((f.temperature_at_m(1.0) - 1000.0).abs() < 1e-9);
        let profile = f.profile_c(5);
        assert_eq!(profile.len(), 5);
        assert!(profile.iter().all(|t| t.is_finite()));
    }

    #[test]
    fn the_deposition_is_normalised_and_material_weighted() {
        let eta = vec![0.1; 32];
        let q = deposition_w_m3(800.0, 8.0e-8, 300e-6, 750e-6 / 32.0, 32, &eta);
        // Total power the profile hands to the grid, before the absorptivity:
        // exactly the absorbed fraction, no more (the profile only partitions).
        let total: f64 = q.iter().sum::<f64>() * 8.0e-8 * (750e-6 / 32.0);
        assert!((total - 80.0).abs() < 1e-9, "deposited {total} W");
        // Decaying with depth.
        assert!(q[0] > q[1] && q[1] > q[31]);
        // A worse-coupling partner keeps less of the same beam.
        let cu_eta = vec![0.05; 32];
        let q_cu = deposition_w_m3(800.0, 8.0e-8, 300e-6, 750e-6 / 32.0, 32, &cu_eta);
        assert!((q_cu[0] / q[0] - 0.5).abs() < 1e-12);
        // Zero power deposits nothing.
        let q0 = deposition_w_m3(0.0, 8.0e-8, 300e-6, 750e-6 / 32.0, 32, &eta);
        assert!(q0.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_bad_grid_or_step_is_refused() {
        let m = al();
        for cells in [0usize, 4, ThermalField::MIN_CELLS - 1] {
            let err = std::panic::catch_unwind(|| {
                ThermalField::new(&[Layer::new(m.clone(), 1e-3)], cells, 25.0)
            });
            assert!(err.is_err(), "{cells} cells must be refused");
        }
        assert!(std::panic::catch_unwind(|| ThermalField::new(&[], 32, 25.0)).is_err());
        assert!(std::panic::catch_unwind(|| ThermalField::new(
            &[Layer::new(m.clone(), 0.0)],
            32,
            25.0
        ))
        .is_err());
        let mut f = field(16);
        let src = vec![0.0; 16];
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || f.step_implicit(0.0, &src, 0.0)
        ))
        .is_err());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || f.step_implicit(1.0e-3, &src, -1.0)
        ))
        .is_err());
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.step_implicit(
                1.0e-3,
                &src[..15],
                0.0
            )))
            .is_err()
        );
    }

    #[test]
    fn the_tridiagonal_solver_matches_a_hand_solved_system() {
        // A 3x3 system with a known solution, plus the degenerate 1x1 case.
        let sub = [0.0, 1.0, 1.0];
        let diag = [4.0, 4.0, 4.0];
        let sup = [1.0, 1.0, 0.0];
        let mut d = [6.0, 11.0, 10.0];
        solve_tridiagonal(&sub, &diag, &sup, &mut d);
        // 4a + b = 6; a + 4b + c = 11; b + 4c = 10 -> a = 1, b = 2, c = 2.
        for (got, want) in d.iter().zip([1.0, 2.0, 2.0]) {
            assert!((got - want).abs() < 1e-12, "{d:?}");
        }
        let mut one = [3.0];
        solve_tridiagonal(&[0.0], &[2.0], &[0.0], &mut one);
        assert!((one[0] - 1.5).abs() < 1e-12);
    }
}
