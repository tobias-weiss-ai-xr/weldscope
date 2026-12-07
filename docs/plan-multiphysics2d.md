# Plan: push the reduced-order model toward 2-D axisymmetric multiphysics

This is still **model-level only**: no validated CFD/FEA, no measured material
data, no predicted weld penetration. The goal is to move from one depth column
to a 2-D axisymmetric thermal/melt field with phenomenological keyhole physics,
recoil, Marangoni/radial spread, plume attenuation and spatter — while keeping
the zero-dependency Rust workspace.

## What changes

- Depth × radius axisymmetric thermal field (not one column).
- Temperature-dependent conductivity and specific heat, labelled assumptions.
- Gaussian laser deposition with a radial profile, whose effective radius widens with cavity depth (a labelled beam-divergence term), and a temperature-dependent effective absorptivity (a labelled frontier-inspired slope), plus a scalar beam-incidence projection `cos(theta)` inspired by the angle-dependent part of Aryan 2026 — a geometric projection, not a Fresnel law.
- Melt pool width and keyhole radius from the temperature thresholds.
- Phenomenological recoil pressure / keyhole growth.
- Radial Marangoni-like melt spread and plume attenuation as model terms.
- Spatter/pore instability flags from the modelled keyhole.
- A separate `StationModel2D` with `scan()`, `depth_um()`, `melt_pool_width_um()`, `keyhole_radius_um()`, `recoil_pressure_pa()`, `spatter_rate()`.
- `e2e --physical2d` as a comparison mode, not a replacement for the empirical map.

## What does not change

- No OpenFOAM/FEniCS/MOOSE or new third-party crate.
- No full 3-D VOF, no real plume chemistry, no measured cross-section calibration.
- The empirical map remains the default; the 2-D model is a labelled comparison.
- The site stays synthetic, model-level, not-to-scale and non-predictive.

## Tasks

### `MP-2D-SOURCES`
Add ledger assumptions for temperature coefficients, recoil pressure ratio,
Marangoni gradient, plume attenuation and the 2-D grid/model choices. Document
the basis from LaserbeamFoam/beamWeldFoam/OptiPuls and from Schmoeller’s keyhole
vs melt-pool distinction.

### `MP-2D-CORE`
Add `field2d` and `StationModel2D` to `crates/multiphysics`; update workspace
and lock. Tests for radial spread, power/speed monotonicity, finite fields,
keyhole radius, melt pool width, recoil/spatter flags, and joint clamp.

### `MP-2D-PIPELINE`
Add `--physical2d` to `e2e`, use `StationModel2D`, report `model:
"multiphysics2d"`, keep finite KPIs and the same disclaimers. Tests.

### `MP-2D-SITE`
Update `web/simulation.html` to describe the 2-D axisymmetric chain and its
phenomenological terms; keep model-level, not-validated and no-penetration text.
