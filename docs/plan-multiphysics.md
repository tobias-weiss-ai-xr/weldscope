# Plan: reduced-order physical multiphysics welding-station model

This is a **model-level physical model**, not a validated CFD/FEA simulation and
not silicon. The aim is to replace the lumped `d_ss(P,v)` keyhole map with a
coupled thermal/melt/optical/control model that is physically structured and
keeps the existing provenance and no-penetration rules.

## Scope and limits

In scope:

- 1D depth-resolved thermal conduction in the workpiece;
- phase change / melt front and a latent-heat sink;
- keyhole depth coupled to the melt field and laser power/speed;
- OCT depth observation from the modelled keyhole;
- actuator lag and closed-loop control;
- station transport/latency as a separate model layer.

Out of scope:

- 3D melt-pool convection, Marangoni flow, recoil pressure, plume attenuation;
- real optics, detector calibration, EMC, thermal runaway;
- measured material properties or measured weld samples;
- predicted weld penetration.

Every constant that is not in the embedded corpus is an `assumption` in
`config/sources.json` with a `why`, not a measured figure.


## What similar projects teach — and what we adopt

| Project | What it does | What we adopt | What we do not adopt |
|---|---|---|---|
| **LaserbeamFoam** (OpenFOAM, GPLv3) | VOF laser-substrate multiphysics: ray tracing/Fresnel absorption, recoil pressure, Marangoni/surface tension, latent heat, phase change; validated welding cases. | The physics checklist: absorbed laser power, phase change with latent heat, recoil/keyhole, melt pool, spatter/pore mechanisms. | Full 3D CFD/OpenFOAM dependency; not real-time at 250 kHz; too expensive for this site. |
| **beamWeldFoam** (OpenFOAM, GPLv3) | Same family; phenomenological recoil, latent heat, Marangoni, buoyancy, beam heat source; Ti6Al4V validation. | Recoil and melt-pool instability as model terms; validation mindset. | Full VOF solver and mesh. |
| **OptiPuls** (FEniCS, GPLv3) | PDE model + optimization of pulsed laser welding of aluminium. | PDE/energy-balance structure and parameter optimization mindset. | FEniCS dependency; pulse-only scope. |
| **MALAMUTE** (MOOSE, LGPL) | ALE/level-set laser melting/welding. | Level-set/phase-front idea for the melt/keyhole boundary. | MOOSE dependency and full thermo-mechanics. |
| **Schmoeller et al. 2020** (J. Laser Appl. 32, 022036) | Thermal weld-pool simulation calibrated to metallography; shows OCT keyhole depth differs from melt-pool depth via a melt film below the keyhole. | **Keyhole depth ≠ melt-pool depth**: model the optical keyhole cavity and the melt film separately. | No claim that our calibration equals their metallographic calibration. |
| **Will et al. 2022** (Micromachines 13, 2243) | Scanning OCT depth algorithms; intensity accumulation, segmentation, instability limits. | Signal-processing structure: segment, integrate intensity in ROI, reject unstable/dark scans. | No reimplementation of their exact algorithms or measured accuracy. |
| **Webster 2012 ICI thesis** | Real-time inline coherent imaging and closed-loop depth control. | Optical depth + feedback framing. | No hardware/laser calibration. |
| **WeldCraft** (open-source weld scripts, MIT) | Hydrogen/heat weld simulation scripts for thick steel. | Open-source, provenance-first workflow. | Different process; not a laser-keyhole model. |

### Adopted design consequence

The physical model should have **two depths**:

1. **melt-pool depth** from the thermal/phase field;
2. **optical keyhole depth** from the vapour cavity / melt film.

The OCT A-scan observes the optical keyhole, while the report's “depth” is the
modelled keyhole depth. The melt film below the keyhole is a modelled layer, not
a measured OCT offset. This directly follows Schmoeller et al. 2020 and prevents
the current map from pretending the OCT depth equals the melt depth.

### Validation posture

LaserbeamFoam/beamWeldFoam/OptiPuls show that credible multiphysics needs
experimental validation and expensive 3D CFD. WeldScope cannot reproduce that
without hardware, measured cross-sections, material calibration and a CFD stack.
So the deliverable is a **reduced-order, source-labelled physical model** with
published anchors (Al/Cu, 650/800 W, 175 mm/s) and explicit non-claims — not a
validated CFD replacement.

## Tasks

### 1. `MP-SOURCES`
Add source/assumption entries for the material and optical constants the
thermal model needs: Al/Cu density, thermal conductivity, specific heat,
melting temperature, latent heat and effective absorptivity. Cite or label
assumptions; do not dress them as measured. Update `docs/literature.md` and
`docs/design-fpga-ai.md`.

### 2. `MP-CORE`
Create `crates/multiphysics` as a workspace member (with `Cargo.lock` updated):

- `Material` constants and explicit provenance labels;
- 1D finite-difference thermal field with CFL-safe time step;
- melt front / latent heat phase change;
- `StationModel::advance_with_input(power_w, speed_mm_s)`;
- `depth_um()`, `temperature_c()`, `blow_through()`;
- tests: more power deepens, more speed shallows, joint clamp, finite fields,
  monotone temperature, no blow-through in a thick joint.

No new third-party dependencies.

### 3. `MP-PIPELINE`
Add a physical-model mode to `crates/pipeline` and `e2e`:

- `--physical` selects `multiphysics::StationModel`;
- the same chain, controller, actuator and report;
- keep the empirical map path as the default/comparison;
- tests that the physical mode runs, stays finite, and reports the same KPI
  shape; docs explain it is a physical model, not a validated weld.

### 4. `MP-SITE`
Update the Pages simulation map and station playback to show the physical chain:
thermal/melt field -> keyhole depth -> OCT A-scan -> chain/control -> actuator ->
report. Keep the model-level, synthetic, not-to-scale and no-penetration text.
